use grammers_client::Client;
use grammers_tl_types as tl;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keep {
    Unmuted,
    Folders,
    All,
}

#[derive(Clone, Copy, Debug)]
pub enum Change {
    Keep(Keep),
    UnknownSenders(bool),
    ReadMarks { previous:bool, hidden:bool },
    Gifts { previous:Gifts, value:Gifts },
    Messages { previous:Messages, value:Messages },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Gifts {
    pub display:bool,
    // Order matches GiftsAutoSavePrivacyController, not the bit order on the wire.
    pub blocked:[bool;5],
}
impl Gifts {
    fn read(s:&tl::types::GlobalPrivacySettings)->Self {
        let blocked=match &s.disallowed_gifts {
            Some(tl::enums::DisallowedGiftsSettings::Settings(g))=>[
                g.disallow_limited_stargifts,g.disallow_unlimited_stargifts,
                g.disallow_unique_stargifts,g.disallow_stargifts_from_channels,g.disallow_premium_gifts
            ],
            None=>[false;5],
        };
        Self { display:s.display_gifts_button,blocked }
    }
    fn write(self,s:&mut tl::types::GlobalPrivacySettings) {
        s.display_gifts_button=self.display;
        let [limited,unlimited,unique,channels,premium]=self.blocked;
        s.disallowed_gifts=self.blocked.contains(&true).then(||tl::types::DisallowedGiftsSettings{
            disallow_limited_stargifts:limited,disallow_unlimited_stargifts:unlimited,
            disallow_unique_stargifts:unique,disallow_stargifts_from_channels:channels,
            disallow_premium_gifts:premium
        }.into());
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Messages {
    #[default] Everyone,
    Premium,
    Stars(i64),
}
impl Messages {
    fn read(s:&tl::types::GlobalPrivacySettings)->Self{
        if s.new_noncontact_peers_require_premium{Self::Premium}
        else if let Some(value)=s.noncontact_peers_paid_stars.filter(|v|*v>0){Self::Stars(value)}
        else{Self::Everyone}
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub display_passkeys:bool,
    pub passkeys_max:usize,
    pub paid:bool,
    pub premium_free:bool,
    pub max:i64,
    pub commission:i32,
    pub withdraw:f64,
}
impl Default for Limits {
    fn default()->Self{
        Self {display_passkeys:false,passkeys_max:10,paid:false,premium_free:false,max:10_000,commission:850,withdraw:1.3}
    }
}

#[derive(Clone, Debug)]
pub struct Preferences {
    pub hide_read_marks:bool,
    pub gifts:Gifts,
    pub messages:Messages,
    pub limits:Option<Limits>,
    pub keep: Keep,
    pub unknown_senders: bool,
    pub may_autoarchive: Option<bool>,
}

impl Preferences {
    fn from_settings(s: &tl::types::GlobalPrivacySettings, may_autoarchive: Option<bool>) -> Self {
        let keep = if s.keep_archived_unmuted {
            Keep::All
        } else if s.keep_archived_folders {
            Keep::Folders
        } else {
            Keep::Unmuted
        };
        Self {
            keep,
            unknown_senders: s.archive_and_mute_new_noncontact_peers,
            may_autoarchive,
            hide_read_marks:s.hide_read_marks,
            gifts:Gifts::read(s),
            messages:Messages::read(s),
            limits:None,
        }
    }
}

fn update(s: &mut tl::types::GlobalPrivacySettings, change: Change) -> anyhow::Result<()> {
    const CONFLICT:&str="Правила изменились на другом устройстве. Откройте настройки заново.";
    match change {
        Change::Keep(mode) => {
            s.keep_archived_unmuted = mode == Keep::All;
            s.keep_archived_folders = mode != Keep::Unmuted;
        }
        Change::UnknownSenders(enabled) => s.archive_and_mute_new_noncontact_peers = enabled,
        Change::ReadMarks{previous,hidden}=>{
            anyhow::ensure!(s.hide_read_marks==previous,CONFLICT);
            s.hide_read_marks=hidden;
        }
        Change::Gifts{previous,value}=>{
            anyhow::ensure!(Gifts::read(s)==previous,CONFLICT);
            value.write(s);
        }
        Change::Messages{previous,value}=>{
            anyhow::ensure!(Messages::read(s)==previous,CONFLICT);
            let stars=match value {
                Messages::Stars(amount)=>{anyhow::ensure!(amount>0,"Некорректная цена сообщения");Some(amount)}
                _=>None,
            };
            s.new_noncontact_peers_require_premium=value==Messages::Premium;
            s.noncontact_peers_paid_stars=stars;
        }
    }
    Ok(())
}

async fn permissions(client: &Client) -> (bool,Limits) {
    let (config, user) = tokio::join!(
        client.invoke(&tl::functions::help::GetAppConfig { hash: 0 }),
        client.get_me()
    );
    let mut allowed=user.is_ok_and(|user| matches!(user.raw, tl::enums::User::User(value) if value.premium));
    let mut limits=Limits::default();
    if let Ok(tl::enums::help::AppConfig::Config(config))=config
        && let tl::enums::Jsonvalue::JsonObject(object)=config.config{
        use tl::enums::Jsonvalue::*;
        for tl::enums::JsonobjectValue::JsonObjectValue(entry) in object.value {
            match (entry.key.as_str(),entry.value) {
                ("autoarchive_setting_available", JsonBool(b))=>allowed|=b.value,
                ("settings_display_passkeys", JsonBool(b))=>limits.display_passkeys=b.value,
                ("passkeys_account_passkeys_max",JsonNumber(n)) if n.value>=0.=>limits.passkeys_max=n.value as usize,
                ("stars_paid_messages_available", JsonBool(b))=>limits.paid=b.value,
                ("new_noncontact_peers_require_premium_without_ownpremium",JsonBool(b))=>limits.premium_free=b.value,
                ("stars_paid_message_amount_max",JsonNumber(n))if n.value>=1.=>limits.max=n.value as i64,
                ("stars_paid_message_commission_permille",JsonNumber(n))=>limits.commission=(n.value as i32).clamp(0,1000),
                ("stars_usd_withdraw_rate_x1000",JsonNumber(n))if n.value>=0.=>limits.withdraw=n.value/1000.,
                _=>()
            }
        }
    }
    (allowed,limits)
}

pub async fn run(client: &Client, change: Option<Change>) -> anyhow::Result<Preferences> {
    let fetch = client.invoke(&tl::functions::account::GetGlobalPrivacySettings {});
    if let Some(change) = change {
        // SetGlobalPrivacySettings replaces the whole object, including unrelated gift and read options.
        let tl::enums::GlobalPrivacySettings::Settings(mut settings) = fetch.await?;
        update(&mut settings, change)?;
        let tl::enums::GlobalPrivacySettings::Settings(result) = client
            .invoke(&tl::functions::account::SetGlobalPrivacySettings {
                settings: settings.into(),
            })
            .await?;
        Ok(Preferences::from_settings(&result, None))
    } else {
        let (settings, (allowed,limits)) = tokio::join!(fetch, permissions(client));
        let tl::enums::GlobalPrivacySettings::Settings(settings) = settings?;
        let mut prefs=Preferences::from_settings(&settings,Some(allowed));prefs.limits=Some(limits);Ok(prefs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn global_privacy_changes_are_narrow_and_reject_conflicts() {
        let mut s=tl::types::GlobalPrivacySettings{
            archive_and_mute_new_noncontact_peers:true,keep_archived_unmuted:false,keep_archived_folders:true,
            hide_read_marks:true,new_noncontact_peers_require_premium:false,
            display_gifts_button:false,noncontact_peers_paid_stars:None,disallowed_gifts:None};
        for bit in 0..5{
            let old=Gifts::read(&s);
            let mut value=Gifts{display:true,..Default::default()};
            value.blocked[bit]=true;
            update(&mut s,Change::Gifts{previous:old,value}).unwrap();
            assert_eq!(Gifts::read(&s),value);
        }
        let gifts=Gifts::read(&s);
        for target in [Messages::Stars(10),Messages::Premium,Messages::Everyone]{
            let previous=Messages::read(&s);
            let action=Change::Messages{previous,value:target};
            update(&mut s,action).unwrap();
            assert_eq!(Messages::read(&s),target);
            let saved=s.clone();
            assert!(update(&mut s,action).is_err());
            assert_eq!(s,saved);
            assert_eq!(Gifts::read(&s),gifts);
            assert!(s.hide_read_marks&&s.archive_and_mute_new_noncontact_peers&&s.keep_archived_folders);
        }
    }

    #[test]
    fn changing_archive_behavior_preserves_cloud_privacy_settings() {
        let mut settings = tl::types::GlobalPrivacySettings {
            archive_and_mute_new_noncontact_peers: true,
            keep_archived_unmuted: false,
            keep_archived_folders: false,
            hide_read_marks: true,
            new_noncontact_peers_require_premium: true,
            display_gifts_button: true,
            noncontact_peers_paid_stars: Some(30),
            disallowed_gifts: None,
        };
        for keep in [Keep::Folders, Keep::All, Keep::Unmuted] {
            update(&mut settings, Change::Keep(keep)).unwrap();
            let result = Preferences::from_settings(&settings, None);
            assert_eq!(result.keep, keep);
            assert!(result.unknown_senders);
            assert_eq!(settings.noncontact_peers_paid_stars, Some(30));
            assert!(
                settings.display_gifts_button
                    && settings.hide_read_marks
                    && settings.new_noncontact_peers_require_premium
            );
        }
    }
}
