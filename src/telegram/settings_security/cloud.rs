use super::{Client,InvocationError,Zeroizing,crypto,t,e,f,rpc};
use crate::telegram::auth;
type Sensitive=Zeroizing<String>;
type Input=t::account::PasswordInputSettings;
type Result<T>=std::result::Result<T,String>;

pub(crate) enum Action{
    Check(Sensitive),
    Save{old:Sensitive,new:Sensitive,hint:String,email:Option<String>},
    ChangeEmail{password:Sensitive,email:String},
    Disable{password:Sensitive,had_passport:bool},
    ConfirmEmail(Sensitive),
    Resend,
    CancelEmail,
    RequestRecovery,
    CheckRecovery(Sensitive),
    Recover{code:Sensitive,new:Sensitive,hint:String},
    Reset,
    CancelReset,
}
pub(crate) enum ResultStep {
    Checked, Updated, EmailCode(usize), Resent, Recovery(String), RecoveryChecked, Reload,
}

const STALE:&str="Настройки изменились на другом устройстве. Откройте раздел заново.";
const FAILED:&str="Не удалось обновить настройки. Попробуйте ещё раз.";

async fn latest(client:&Client)->Result<t::account::Password>{
    let e::account::Password::Password(p)=client.invoke(&f::GetPassword{}).await.map_err(rpc)?;
    Ok(p)
}
async fn work<T:Send+'static>(task:impl FnOnce()->Result<T>+Send+'static)->Result<T>{
    tokio::task::spawn_blocking(task).await.map_err(|_|FAILED.to_owned())?
}

fn proof_args(old:&str, password:&t::account::Password)->Result<e::InputCheckPasswordSrp>{
    if password.has_password == old.is_empty(){return Err(STALE.into());}
    crypto::proof(password,old)
}

pub(in crate::telegram) async fn withdrawal_proof(client:&Client,secret:Sensitive)->Result<e::InputCheckPasswordSrp>{
    let params=latest(client).await?;
    if secret.is_empty() || !params.has_password{return Err(STALE.into());}
    work(move||proof_args(&secret,&params)).await
}

async fn verified(client:&Client,old:Sensitive)->Result<t::account::PasswordSettings>{
    let params=latest(client).await?;
    if old.is_empty() || !params.has_password{return Err(STALE.into());}
    let password=work(move||proof_args(&old,&params)).await?;
    let e::account::PasswordSettings::Settings(info)=client.invoke(&f::GetPasswordSettings{password}).await.map_err(rpc)?;
    Ok(info)
}

fn new_settings(password:&t::account::Password,new:&str,hint:String,email:Option<String>,passport:Option<Zeroizing<[u8;32]>>)->Result<Input>{
    if new.is_empty() || new==hint{return Err("Пароль не должен совпадать с подсказкой.".into());}
    let (algo,hash)=crypto::verifier(&password.new_algo,new)?;
    let wrapped=passport.map(|secret|crypto::wrap_passport(secret,&password.new_secure_algo,new)).transpose()?;
    Ok(Input{new_algo:Some(algo),new_password_hash:Some(hash),hint:Some(hint),email,new_secure_settings:wrapped})
}
fn email_only(email:String)->Input{
    Input{new_algo:None,new_password_hash:None,hint:None,email:Some(email),new_secure_settings:None}
}
fn disable()->Input{
    Input{new_algo:Some(e::PasswordKdfAlgo::Unknown),new_password_hash:Some(Vec::new()),hint:Some(String::new()),email:None,new_secure_settings:None}
}
fn success(ok:bool,step:ResultStep)->Result<ResultStep>{if ok{Ok(step)}else{Err(FAILED.into())}}

async fn update(client:&Client,password:e::InputCheckPasswordSrp,input:Input)->Result<ResultStep>{
    match client.invoke(&f::UpdatePasswordSettings{password,new_settings:input.into()}).await {
        Ok(ok)=>success(ok,ResultStep::Updated),
        Err(InvocationError::Rpc(err)) if err.name=="EMAIL_UNCONFIRMED" => Ok(ResultStep::EmailCode(err.value.unwrap_or(0).min(32) as usize)),
        Err(err)=>Err(rpc(err)),
    }
}

pub(super) async fn run(client:&Client,action:Action)->Result<ResultStep>{
    use Action::*;
    match action{
        Check(pass)=>{
            verified(client,pass).await?;
            Ok(ResultStep::Checked)
        }
        Save{old,new,hint,email}=>{
            // Read Passport under the old proof, then request a fresh, unused SRP challenge.
            let wrapped=if old.is_empty(){None}else{verified(client,old.clone()).await?.secure_settings};
            let params=latest(client).await?;
            if params.has_secure_values && wrapped.is_none(){return Err(STALE.into());}
            let (proof,input)=work(move||{
                let secret=wrapped.as_ref().map(|s|crypto::unwrap_passport(s,&old)).transpose()?;
                let proof=proof_args(&old,&params)?;
                let input=new_settings(&params,&new,hint,email,secret)?;
                Ok((proof,input))
            }).await?;
            update(client,proof,input).await
        }
        ChangeEmail{password,email}=>{
            let info=latest(client).await?;
            if password.is_empty()||email.is_empty(){return Err(STALE.into());}
            let proof=work(move||proof_args(&password,&info)).await?;
            update(client,proof,email_only(email)).await
        }
        Disable{password,had_passport}=>{
            let info=latest(client).await?;
            if password.is_empty()||info.has_secure_values!=had_passport{return Err(STALE.into());}
            let proof=work(move||proof_args(&password,&info)).await?;
            update(client,proof,disable()).await
        }
        Resend=>success(client.invoke(&f::ResendPasswordEmail{}).await.map_err(rpc)?,ResultStep::Resent),
        ConfirmEmail(code)=>success(client.invoke(&f::ConfirmPasswordEmail{code:code.to_string()}).await.map_err(rpc)?,ResultStep::Updated),
        CancelEmail=>success(client.invoke(&f::CancelPasswordEmail{}).await.map_err(rpc)?,ResultStep::Reload),
        RequestRecovery=>{
            let pattern=auth::request_password_recovery(client).await.map_err(rpc)?.email_pattern;
            Ok(ResultStep::Recovery(pattern))
        }
        CheckRecovery(code)=>success(auth::check_recovery_password(client,code.to_string()).await.map_err(rpc)?,ResultStep::RecoveryChecked),
        Recover{code,new,hint}=>{
            let params=latest(client).await?;
            if !params.has_password || !params.has_recovery || code.is_empty(){return Err(STALE.into());}
            let input=if new.is_empty(){None}else{Some(work(move||new_settings(&params,&new,hint,None,None)).await?.into())};
            match auth::recover_password(client,code.to_string(),input).await.map_err(rpc)?{
                e::auth::Authorization::Authorization(_)=>Ok(ResultStep::Updated),
                _=>Err(FAILED.into())
            }
        }
        Reset=>{
            use e::account::ResetPasswordResult as R;
            match client.invoke(&f::ResetPassword{}).await.map_err(rpc)?{
                R::ResetPasswordFailedWait(w)=>Err(format!("Повторить сброс можно {}.",crate::model::format_day(w.retry_date.into()))),
                R::ResetPasswordRequestedWait(_)|R::ResetPasswordOk=>Ok(ResultStep::Reload)
            }
        }
        CancelReset=>success(client.invoke(&f::DeclinePasswordReset{}).await.map_err(rpc)?,ResultStep::Reload),
    }
}

#[test]
fn email_edit_is_not_a_password_replacement_or_a_removal(){
    let data=email_only("test@example.invalid".into());
    assert!(data.email.is_some()&&data.new_algo.is_none()&&data.hint.is_none()&&data.new_password_hash.is_none()&&data.new_secure_settings.is_none());
    let data=disable();
    assert!(data.email.is_none()&&data.new_password_hash.as_deref()==Some(&[][..])&&matches!(data.new_algo,Some(e::PasswordKdfAlgo::Unknown)));
}
