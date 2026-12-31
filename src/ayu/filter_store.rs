use super::filters::{Change, Rule};
use libsql::{Connection, params};
use std::collections::BTreeSet;

pub async fn load(db: &Connection) -> libsql::Result<Vec<Rule>> {
    let mut rows=db.query("SELECT id,text,enabled,reversed,caseInsensitive,dialogId FROM RegexFilter ORDER BY rowid",()).await?;
    let mut rules = Vec::new();
    while let Some(row) = rows.next().await? {
        rules.push(Rule {
            id: row.get(0)?,
            text: row.get(1)?,
            enabled: row.get::<i64>(2)? != 0,
            reversed: row.get::<i64>(3)? != 0,
            insensitive: row.get::<i64>(4)? != 0,
            dialog: row.get(5)?,
            excluded: BTreeSet::new(),
        });
    }
    let mut rows = db
        .query(
            "SELECT filterId, dialogId FROM RegexFilterGlobalExclusion",
            (),
        )
        .await?;
    while let Some(row) = rows.next().await? {
        let id = row.get::<Vec<u8>>(0)?;
        if let Some(r) = rules.iter_mut().find(|r| r.id == id) {
            r.excluded.insert(row.get(1)?);
        }
    }
    Ok(rules)
}
pub async fn change(db: &Connection, change: Change) -> Result<Vec<Rule>, String> {
    let (before, save, remove) = match change {
        Change::Save(rule) => (None, vec![rule], vec![]),
        Change::Delete(id) => (None, vec![], vec![id]),
        Change::Replace { before, after } => {
            let kept: BTreeSet<_> = after.iter().map(|r| &r.id).collect();
            let remove = before
                .iter()
                .filter(|r| !kept.contains(&r.id))
                .map(|r| r.id.clone())
                .collect();
            let existing: std::collections::BTreeMap<_, _> =
                before.iter().map(|r| (&r.id, r)).collect();
            let save = after
                .into_iter()
                .filter(|r| existing.get(&r.id).copied() != Some(r))
                .collect();
            (Some(before), save, remove)
        }
    };
    for r in &save {
        super::filters::validate(r)?;
    }
    let tx = db.transaction().await.map_err(|e| e.to_string())?;
    if let Some(expected) = before
        && load(&tx).await.map_err(|e| e.to_string())? != expected
    {
        return Err("Список фильтров изменился. Повторите действие.".to_owned());
    }
    for r in save {
        let id = if r.id.is_empty() {
            uuid::Uuid::new_v4().as_bytes().to_vec()
        } else {
            r.id
        };
        tx.execute("INSERT INTO RegexFilter(id,text,enabled,reversed,caseInsensitive,dialogId) VALUES(?,?,?,?,?,?) ON CONFLICT(id) DO UPDATE SET text=excluded.text,enabled=excluded.enabled,reversed=excluded.reversed,caseInsensitive=excluded.caseInsensitive,dialogId=excluded.dialogId",params![id.clone(),r.text,i64::from(r.enabled),i64::from(r.reversed),i64::from(r.insensitive),r.dialog]).await.map_err(|e|e.to_string())?;
        tx.execute(
            "DELETE FROM RegexFilterGlobalExclusion WHERE filterId=?",
            params![id.clone()],
        )
        .await
        .map_err(|e| e.to_string())?;
        for did in r.excluded {
            tx.execute(
                "INSERT INTO RegexFilterGlobalExclusion(filterId,dialogId) VALUES(?,?)",
                params![id.clone(), did],
            )
            .await
            .map_err(|e| e.to_string())?;
        }
    }
    for id in remove {
        tx.execute(
            "DELETE FROM RegexFilterGlobalExclusion WHERE filterId=?",
            params![id.clone()],
        )
        .await
        .map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM RegexFilter WHERE id=?", params![id])
            .await
            .map_err(|e| e.to_string())?;
    }
    tx.commit().await.map_err(|e| e.to_string())?;
    load(db).await.map_err(|e| e.to_string())
}
