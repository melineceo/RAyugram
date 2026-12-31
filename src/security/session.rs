//! Keep grammers' peer and update tables intact. Only the MTProto keys need
//! to cross this boundary, both for existing DCs and for future DC changes.
use super::{Lock, local_key::{self, Key}};
use anyhow::{Context, Result, ensure};
use grammers_session::{BoxFuture, Session, storages::{SqliteSession, SqliteSessionError},
    types::{DcOption, PeerId, PeerInfo, UpdateState, UpdatesState}};
use libsql::{Connection, Transaction, TransactionBehavior, params};
use std::{collections::BTreeMap, fs, path::{Path, PathBuf}, sync::{Arc, Mutex}, time::Duration};
use zeroize::Zeroizing;

pub(crate) struct ProtectedSession {
    inner: Arc<SqliteSession>,
    lock: Lock,
    path: PathBuf,
    slot: u32,
    options: Mutex<BTreeMap<i32, DcOption>>,
    writer: tokio::sync::Mutex<()>,
}

fn binding(slot: u32, dc: i32) -> String {
    format!("RAyugram/1/slot/{slot}/dc/{dc}")
}

async fn connect(path: &Path) -> Result<Connection> {
    let db = libsql::Builder::new_local(path)
        .flags(libsql::OpenFlags::SQLITE_OPEN_READ_WRITE).build().await?.connect()?;
    db.busy_timeout(Duration::from_secs(2))?;
    Ok(db)
}

async fn protected(db: &Connection) -> Result<bool> {
    Ok(db.query("SELECT 1 FROM sqlite_master WHERE type='table' AND name='ray_protected_dc'", ()).await?
        .next().await?.is_some())
}

async fn init(tx: &Connection) -> Result<()> {
    tx.execute("CREATE TABLE IF NOT EXISTS ray_protected_dc(dc_id INTEGER PRIMARY KEY, sealed BLOB NOT NULL)", ()).await?;
    // Also refuse a legacy client's plaintext INSERT OR REPLACE.
    tx.execute("CREATE TRIGGER IF NOT EXISTS ray_protected_insert BEFORE INSERT ON dc_option
        WHEN NEW.auth_key IS NOT NULL BEGIN SELECT RAISE(ABORT, 'passcode required'); END", ()).await?;
    Ok(())
}

async fn store(tx: &Connection, key: &Key, slot: u32, id: i32, auth: &[u8]) -> Result<()> {
    ensure!(auth.len()==256,"Некорректная длина ключа сеанса");
    let sealed = local_key::seal(key, binding(slot,id).as_bytes(), auth)?;
    tx.execute("INSERT OR REPLACE INTO ray_protected_dc (dc_id, sealed) VALUES (?,?)", params![id,sealed]).await?;
    Ok(())
}

async fn read(db: &Connection, key: &Key, slot: u32) -> Result<BTreeMap<i32,Zeroizing<[u8;256]>>> {
    let mut keys = BTreeMap::new();
    let mut rows = db.query("SELECT dc_id, sealed FROM ray_protected_dc", ()).await?;
    while let Some(row) = rows.next().await? {
        let id = row.get::<i32>(0)?;
        let bytes = row.get::<Vec<u8>>(1)?;
        let auth = local_key::open::<256>(key, binding(slot,id).as_bytes(), &bytes)
            .context("Повреждён зашифрованный ключ сеанса")?;
        keys.insert(id, auth);
    }
    Ok(keys)
}

fn profiles(base: &Path) -> Result<Vec<(u32,PathBuf)>> {
    let mut paths = vec![(0,base.to_owned())];
    let accounts = base.with_file_name("accounts");
    if accounts.try_exists()? {
        ensure!(fs::symlink_metadata(&accounts)?.is_dir(),"Недопустимый каталог аккаунтов");
        for item in fs::read_dir(accounts)? {
            let item = item?;
            let Some(slot) = item.file_name().to_str().and_then(|v|v.parse::<u32>().ok()) else {continue};
            if slot != 0 && item.file_name() == std::ffi::OsStr::new(&slot.to_string()) {
                ensure!(item.file_type()?.is_dir(), "Недопустимый каталог профиля");
                paths.push((slot,item.path().join("session.sqlite3")));
            }
        }
    }
    paths.sort_by_key(|(slot,_)| *slot);
    Ok(paths)
}

// Stage every change before publishing the passcode file. On a crash, a
// present envelope means all remaining plaintext rows must be sealed again.
// Removal is ordered the other way around, after every commit.
pub(super) async fn prepare(base: &Path, key: &Key, enable: bool, recover: bool) -> Result<Vec<Transaction>> {
    let mut pending = Vec::new();
    for (slot,path) in profiles(base)? {
        if !path.try_exists()? { continue; }
        let metadata = fs::symlink_metadata(&path)?;
        ensure!(metadata.is_file(), "Недопустимый файл сеанса");
        if metadata.len() == 0 {continue;}
        let db = connect(&path).await?;
        db.query("PRAGMA secure_delete=ON", ()).await?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate).await?;
        let exists = protected(&tx).await?;
        ensure!(!enable || recover || !exists,"Требуется исходный файл код-пароля");
        let keys = if exists {read(&tx,key,slot).await?} else {Default::default()};
        if enable {
            let mut rows = tx.query("SELECT dc_id,auth_key FROM dc_option WHERE auth_key IS NOT NULL", ()).await?;
            let mut raw = Vec::new();
            while let Some(row) = rows.next().await? {
                let id = row.get::<i32>(0)?;
                ensure!(!keys.contains_key(&id), "Конфликт ключей сеанса");
                raw.push((id, Zeroizing::new(row.get::<Vec<u8>>(1)?)));
            }
            drop(rows);
            if exists && raw.is_empty() {
                tx.rollback().await?;
                continue;
            }
            init(&tx).await?;
            for (id,auth) in raw {
                store(&tx,key,slot,id,&auth).await?;
                tx.execute("UPDATE dc_option SET auth_key=NULL WHERE dc_id=?", [id]).await?;
            }
        } else if exists {
            for (id,auth) in keys {
                let changed = tx.execute("UPDATE dc_option SET auth_key=? WHERE dc_id=? AND auth_key IS NULL",
                    params![auth.to_vec(),id]).await?;
                ensure!(changed == 1, "Не удалось восстановить сеанс");
            }
            tx.execute("DROP TRIGGER IF EXISTS ray_protected_insert", ()).await?;
            tx.execute("DROP TABLE ray_protected_dc", ()).await?;
        }
        pending.push(tx);
    }
    Ok(pending)
}

// The user explicitly confirmed 'Log out' while locked. Only reset the local
// Telegram session tables and index. Never touch cloud accounts or media.
pub(super) async fn forget(base:&Path)->Result<()>{
    let mut pending=Vec::new();
    for (_,path) in profiles(base)? {
        if !path.try_exists()? { continue; }
        let metadata=fs::symlink_metadata(&path)?;
        ensure!(metadata.is_file(),"Недопустимый файл сеанса");
        if metadata.len()==0{continue;}
        let db=connect(&path).await?;
        db.query("PRAGMA secure_delete=ON", ()).await?;
        let tx=db.transaction_with_behavior(TransactionBehavior::Immediate).await?;
        for sql in [
            "DROP TRIGGER IF EXISTS ray_protected_insert",
            "DROP TABLE IF EXISTS ray_protected_dc",
            "DELETE FROM dc_option", "DELETE FROM dc_home", "DELETE FROM peer_info",
            "DELETE FROM update_state", "DELETE FROM channel_state",
        ] {
            tx.execute(sql,()).await?;
        }
        pending.push(tx);
    }
    for tx in pending {tx.commit().await?;}
    let index=base.with_file_name("accounts.json");
    if index.try_exists()? {fs::remove_file(index)?;}
    Ok(())
}

impl ProtectedSession {
    pub(crate) async fn open(lock: Lock, path: &Path) -> Result<Arc<Self>> {
        let slot = lock.slot(path)?;
        let key = lock.0.key.read().await;
        ensure!(!lock.cold(), "Требуется код-пароль");
        lock.check_file()?;
        let inner = Arc::new(SqliteSession::open(path).await?);
        let db = connect(path).await?;
        let mut options=BTreeMap::new();
        if protected(&db).await? {
            let key = key.as_ref().context("Требуется код-пароль")?;
            for (id,auth) in read(&db,key,slot).await? {
                let mut dc=inner.dc_option(id)?.context("Неизвестный дата-центр")?;
                ensure!(dc.auth_key.is_none(), "Конфликт ключей сеанса");
                dc.auth_key=Some(*auth);
                options.insert(id,dc);
            }
        } else if key.is_some() {
            // A newly added account has no keys yet.
            ensure!(db.query("SELECT 1 FROM dc_option WHERE auth_key IS NOT NULL LIMIT 1", ()).await?.next().await?.is_none(),
                "Сначала разблокируйте сохранённые сеансы");
        }
        drop(key);
        Ok(Arc::new(Self{inner,lock,path:path.to_owned(),slot,options:Mutex::new(options),writer:Default::default()}))
    }

    pub(crate) fn inner(&self) -> Arc<SqliteSession> {
        self.inner.clone()
    }

    async fn save(&self, dc: &DcOption) -> Result<()> {
        let _writing=self.writer.lock().await;
        let key=self.lock.0.key.read().await;
        self.lock.check_file()?;
        if let Some(key)=key.as_ref() {
            let db=connect(&self.path).await?;
            let tx=db.transaction_with_behavior(TransactionBehavior::Immediate).await?;
            init(&tx).await?;
            tx.execute("INSERT OR REPLACE INTO dc_option(dc_id, ipv4, ipv6, auth_key) VALUES(?,?,?,NULL)",
                params![dc.id,dc.ipv4.to_string(),dc.ipv6.to_string()]).await?;
            if let Some(auth)=&dc.auth_key {
                store(&tx,key,self.slot,dc.id,auth).await?;
            } else {
                tx.execute("DELETE FROM ray_protected_dc WHERE dc_id=?", [dc.id]).await?;
            }
            tx.commit().await?;
        } else {
            self.inner.set_dc_option(dc).await?;
        }
        self.options.lock().map_err(|_|SqliteSessionError::Poisoned)?.insert(dc.id,dc.clone());
        Ok(())
    }
}

impl Session for ProtectedSession {
    type Error = SqliteSessionError;
    fn home_dc_id(&self)->Result<i32,Self::Error>{self.inner.home_dc_id()}
    fn set_home_dc_id(&self,dc:i32)->BoxFuture<'_,Result<(),Self::Error>>{self.inner.set_home_dc_id(dc)}
    fn dc_option(&self,id:i32)->Result<Option<DcOption>,Self::Error>{
        if let Some(dc)=self.options.lock().map_err(|_|SqliteSessionError::Poisoned)?.get(&id){
            return Ok(Some(dc.clone()));
        }
        self.inner.dc_option(id)
    }
    fn set_dc_option(&self,dc:&DcOption)->BoxFuture<'_,Result<(),Self::Error>>{
        let dc=dc.clone();
        Box::pin(async move {
            self.save(&dc).await.map_err(|error|SqliteSessionError::Sql(libsql::Error::ToSqlConversionFailure(error.into())))
        })
    }
    fn peer(&self,id:PeerId)->BoxFuture<'_,Result<Option<PeerInfo>,Self::Error>>{self.inner.peer(id)}
    fn cache_peer(&self,v:PeerInfo)->BoxFuture<'_,Result<(),Self::Error>>{self.inner.cache_peer(v)}
    fn cache_peers(&self,v:Vec<PeerInfo>)->BoxFuture<'_,Result<(),Self::Error>>{self.inner.cache_peers(v)}
    fn updates_state(&self)->BoxFuture<'_,Result<UpdatesState,Self::Error>>{self.inner.updates_state()}
    fn set_update_state(&self,v:UpdateState)->BoxFuture<'_,Result<(),Self::Error>>{self.inner.set_update_state(v)}
}
