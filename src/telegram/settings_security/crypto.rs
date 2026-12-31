//! MTProto account.passwordInputSettings. Login and current-password checks use
//! grammers SRP; only the new verifier and Passport wrapping are settings-specific.
//! https://core.telegram.org/api/srp and https://core.telegram.org/passport/encryption
use super::{t,e};
use crate::telegram::calls::dh;
use aes::{Aes256,cipher::{Array,BlockCipherDecrypt,BlockCipherEncrypt,KeyInit}};
use num_bigint::BigUint;
use ring::{digest,pbkdf2,rand::{SecureRandom,SystemRandom}};
use zeroize::{Zeroizing,Zeroize};

const BAD:&str="Не удалось проверить параметры облачного пароля. Попробуйте ещё раз.";
const PASSPORT:&str="Не удалось проверить данные Telegram Passport. Пароль не изменён.";
type Params=t::PasswordKdfAlgoSha256Sha256Pbkdf2Hmacsha512iter100000Sha256ModPow;
type Secret=Zeroizing<[u8;32]>;

fn params(algo:&e::PasswordKdfAlgo)->Result<&Params,String>{
    let e::PasswordKdfAlgo::Sha256Sha256Pbkdf2Hmacsha512iter100000Sha256ModPow(a)=algo else{return Err(BAD.into());};
    if a.p!=dh::PRIME || !matches!(a.g,3|4|5|7) || a.salt1.is_empty() || a.salt2.is_empty(){
        return Err(BAD.into());
    }
    Ok(a)
}
fn random(size:usize)->Result<Vec<u8>,String>{
    let mut b=vec![0;size];
    SystemRandom::new().fill(&mut b).map_err(|_|BAD.to_owned())?;
    Ok(b)
}

pub(super) fn proof(data:&t::account::Password,password:&str)->Result<e::InputCheckPasswordSrp,String>{
    if !data.has_password && password.is_empty(){
        return Ok(e::InputCheckPasswordSrp::InputCheckPasswordEmpty);
    }
    if password.is_empty() || !data.has_password{return Err(BAD.into());}
    let a=params(data.current_algo.as_ref().ok_or(BAD)?)?;
    let srp_id=data.srp_id.ok_or(BAD)?;
    let b=data.srp_b.as_deref().ok_or(BAD)?;
    if b.len()>256 || b.iter().all(|&v|v==0) || (b.len()==256 && b>=&a.p[..]){
        return Err(BAD.into());
    }
    // Each MTProto challenge is single use. The exponent must be chosen by the
    // client; the server's secure_random is not a replacement for OS entropy.
    let (m1,public)=grammers_crypto::two_factor_auth::calculate_2fa(
        &a.salt1,&a.salt2,&a.p,&a.g,b.to_vec(),random(256)?,password.as_bytes()
    );
    Ok(e::InputCheckPasswordSrp::Srp(t::InputCheckPasswordSrp{
        srp_id,a:public.to_vec(),m1:m1.to_vec()
    }))
}

fn salted(hash:&'static digest::Algorithm,data:&[u8],salt:&[u8])->digest::Digest{
    let mut ctx=digest::Context::new(hash);
    ctx.update(salt);
    ctx.update(data);
    ctx.update(salt);
    ctx.finish()
}
fn stretch(data:&[u8],salt:&[u8])->Zeroizing<[u8;64]>{
    let mut out=Zeroizing::new([0;64]);
    pbkdf2::derive(pbkdf2::PBKDF2_HMAC_SHA512,100_000u32.try_into().unwrap(),salt,data,out.as_mut());
    out
}
fn ph2(password:&str,s1:&[u8],s2:&[u8])->digest::Digest{
    let x=salted(&digest::SHA256,password.as_bytes(),s1);
    let y=salted(&digest::SHA256,x.as_ref(),s2);
    let z=stretch(y.as_ref(),s1);
    salted(&digest::SHA256,z.as_ref(),s2)
}
pub(super) fn verifier(algo:&e::PasswordKdfAlgo,password:&str)->Result<(e::PasswordKdfAlgo,Vec<u8>),String>{
    if password.is_empty(){return Ok((e::PasswordKdfAlgo::Unknown,Vec::new()));}
    let mut a=params(algo)?.clone();
    a.salt1.extend(random(32)?);
    let hash=ph2(password,&a.salt1,&a.salt2);
    let value=BigUint::from(a.g as u32).modpow(&BigUint::from_bytes_be(hash.as_ref()),&BigUint::from_bytes_be(&a.p)).to_bytes_be();
    let mut padded=vec![0;256];
    padded[256-value.len()..].copy_from_slice(&value);
    Ok((a.into(),padded))
}

fn material(algo:&e::SecurePasswordKdfAlgo,pw:&str)->Result<Zeroizing<[u8;64]>,String>{
    match algo{
        e::SecurePasswordKdfAlgo::Pbkdf2Hmacsha512iter100000(p) if !p.salt.is_empty()=>Ok(stretch(pw.as_bytes(),&p.salt)),
        e::SecurePasswordKdfAlgo::Sha512(p) if !p.salt.is_empty()=>{
            let mut m=Zeroizing::new([0u8;64]);
            m.copy_from_slice(salted(&digest::SHA512,pw.as_bytes(),&p.salt).as_ref());
            Ok(m)
        }
        _=>Err(PASSPORT.into())
    }
}
// Telegram Passport uses exactly two AES-256-CBC blocks, with no padding.
fn crypt(bytes:&mut [u8;32],material:&[u8;64],encrypt:bool){
    let cipher=Aes256::new_from_slice(&material[..32]).expect("fixed key size");
    let mut iv=[0u8;16];
    iv.copy_from_slice(&material[32..48]);
    for part in bytes.chunks_exact_mut(16) {
        let mut input=[0u8;16];
        input.copy_from_slice(part);
        let mut block=Array::from(input);
        if encrypt {
            for (b,v) in block.iter_mut().zip(iv){*b^=v;}
            cipher.encrypt_block(&mut block);
            iv.copy_from_slice(&block);
        }else{
            cipher.decrypt_block(&mut block);
            for (b,v) in block.iter_mut().zip(iv){*b^=v;}
            iv=input;
        }
        part.copy_from_slice(&block);
        block.as_mut_slice().zeroize();
        input.zeroize();
    }
    iv.zeroize();
}
fn id(secret:&[u8])->i64{
    i64::from_le_bytes(digest::digest(&digest::SHA256,secret).as_ref()[..8].try_into().unwrap())
}

pub(super) fn unwrap_passport(old:&e::SecureSecretSettings, password:&str)->Result<Secret,String>{
    let e::SecureSecretSettings::Settings(settings)=old;
    let mut secret=Secret::new(settings.secure_secret.as_slice().try_into().map_err(|_|PASSPORT.to_owned())?);
    crypt(&mut secret,&*material(&settings.secure_algo,password)?,false);
    if secret.iter().map(|&b|u32::from(b)).sum::<u32>()%255!=239 || id(secret.as_ref())!=settings.secure_secret_id {
        return Err(PASSPORT.into());
    }
    Ok(secret)
}

pub(super) fn wrap_passport(mut secret:Secret,new:&e::SecurePasswordKdfAlgo,password:&str)->Result<e::SecureSecretSettings,String>{
    let e::SecurePasswordKdfAlgo::Pbkdf2Hmacsha512iter100000(mut params)=new.clone() else{return Err(PASSPORT.into());};
    params.salt.extend(random(32)?);
    let secure_secret_id=id(secret.as_ref());
    let secure_algo=params.into();
    crypt(&mut secret,&*material(&secure_algo,password)?,true);
    Ok(t::SecureSecretSettings{
        secure_algo,secure_secret:secret.to_vec(),secure_secret_id
    }.into())
}

#[cfg(test)]
mod tests{
    use super::*;
    use grammers_crypto::hex::{from_hex,to_hex};
    #[test]
    fn verifier_digest_and_passport_vectors_from_independent_crypto_provider(){
        assert_eq!(to_hex(ph2("example",b"s1",b"s2").as_ref()),"db0e132a876cf1f538c4a7d1c4f95bee3efb9344a958182c3bd39c24fc25169c");
        let algo=e::SecurePasswordKdfAlgo::from(t::SecurePasswordKdfAlgoPbkdf2Hmacsha512iter100000{salt:b"salt".to_vec()});
        let old=t::SecureSecretSettings{
            secure_algo:algo.clone(),
            secure_secret:from_hex("3c710dc0b2c709357101b9675e68d3517ddf68c75c6dd46376e5d392c3a48062"),
            secure_secret_id:7230494036660128424
        }.into();
        let plain=unwrap_passport(&old,"previous").unwrap();
        let new=wrap_passport(plain.clone(),&algo,"next").unwrap();
        assert_eq!(&plain[..], &unwrap_passport(&new,"next").unwrap()[..]);
        assert!(unwrap_passport(&new,"previous").is_err());
        let e::SecureSecretSettings::Settings(mut broken)=old;
        broken.secure_secret_id+=1;
        assert!(unwrap_passport(&broken.into(),"previous").is_err());
    }
    #[test]
    fn verifier_extends_first_salt_and_rejects_untrusted_parameters(){
        let mut a=Params{salt1:vec![1],salt2:vec![2],p:dh::PRIME.to_vec(),g:3};
        let (algorithm,v)=verifier(&a.clone().into(),"fixture").unwrap();
        let params=params(&algorithm).unwrap();
        assert_eq!(params.salt1.len(),33);
        assert_eq!(params.salt1[0],1);
        assert_eq!(params.salt2,vec![2]);
        assert_eq!(v.len(),256);
        a.p[32]^=1;
        assert!(verifier(&a.into(),"fixture").is_err());
    }
}
