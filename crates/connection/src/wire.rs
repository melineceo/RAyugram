//! MTProxy framing for grammers. Message serialization and authentication stay
//! in grammers. See core.telegram.org/mtproto/mtproto-transports.
use aes::cipher::{KeyIvInit,StreamCipher};
use grammers_mtproto::{DequeBuffer,transport::{Error,Transport,UnpackedOffset}};
use ring::{digest,rand::{SecureRandom,SystemRandom}};

type Cipher=ctr::Ctr128BE<aes::Aes256>;
pub(crate) const LIMIT:usize=1024*1024;
pub(crate) struct MtProxy {
    first:Option<[u8;64]>,
    tx:Cipher,
    rx:Cipher,
    decrypted:usize,
    padded:bool,
}

fn cipher(header:&[u8;64],key:&[u8])->Cipher {
    let mut h=digest::Context::new(&digest::SHA256);
    h.update(&header[8..40]);
    h.update(key);
    Cipher::new_from_slices(h.finish().as_ref(),&header[40..56]).expect("fixed key and IV lengths")
}

impl MtProxy {
    pub fn new(dc:i32,secret:&[u8])->Self {
        let mut init=[0;64];
        let rng=SystemRandom::new();
        loop {
            rng.fill(&mut init).expect("MTProto requires the system random generator");
            if init[0]!=0xef && init[4..8]!=[0;4] &&
                ![*b"HEAD",*b"POST",*b"GET ",*b"OPTI",[0x16,3,1,2],[0xdd;4],[0xee;4]].contains(&init[..4].try_into().unwrap()){
                break;
            }
        }
        Self::with_nonce(dc,secret,init)
    }
    fn with_nonce(dc:i32,secret:&[u8],mut init:[u8;64])->Self{
        let padded=secret.len()!=16;
        let key=if padded{&secret[1..17]}else{secret};
        init[56..60].fill(if padded{0xdd}else{0xef});
        init[60..62].copy_from_slice(&(dc as i16).to_le_bytes());
        let mut tx=cipher(&init,key);
        let mut reverse=init;
        reverse.reverse();
        let rx=cipher(&reverse,key);
        let mut encrypted=init;
        tx.apply_keystream(&mut encrypted);
        init[56..].copy_from_slice(&encrypted[56..]);
        Self{first:Some(init),tx,rx,decrypted:0,padded}
    }
}

impl Transport for MtProxy{
    fn pack(&mut self,buffer:&mut DequeBuffer<u8>){
        if self.padded{
            let mut bytes=[0;16];
            SystemRandom::new().fill(&mut bytes).expect("MTProto requires random padding");
            buffer.extend_back(&bytes[..(bytes[15]&15) as usize]);
            buffer.extend_front(&(buffer.len() as u32).to_le_bytes());
        }else{
            let words=(buffer.len()/4) as u32;
            if words<127{buffer.extend_front(&[words as u8])}
            else {buffer.extend_front(&((words<<8)|127).to_le_bytes());}
        }
        self.tx.apply_keystream(buffer.as_mut());
        if let Some(init)=self.first.take(){buffer.extend_front(&init)}
    }

    fn unpack(&mut self,buffer:&mut[u8])->Result<UnpackedOffset,Error>{
        // The sender can append a partial packet to one already decrypted
        // or move a tail to the start of the buffer between successive calls.
        self.rx.apply_keystream(buffer.get_mut(self.decrypted..).ok_or(Error::BadLen{got:0})?);
        self.decrypted=buffer.len();
        let offset=unpack(buffer,self.padded)?;
        self.decrypted-=offset.next_offset;
        Ok(offset)
    }
}

fn first_word(b:&[u8])->Result<u32,Error>{
    Ok(u32::from_le_bytes(b.get(..4).ok_or(Error::MissingBytes)?.try_into().unwrap()))
}

fn unpack(buffer:&[u8],padded:bool)->Result<UnpackedOffset,Error>{
    let (prefix,len)=if padded{
        (4,first_word(buffer)? as usize)
    }else{
        match *buffer.first().ok_or(Error::MissingBytes)?{
            n @ 1..=126=>(1,usize::from(n)*4),
            127=>{
                let n=(first_word(buffer)?>>8) as usize;
                if n<127{return Err(Error::BadLen{got:n as i32})}
                (4,n*4)
            },
            n=>return Err(Error::BadLen{got:n.into()})
        }
    };
    if !(4..=LIMIT).contains(&len){return Err(Error::BadLen{got:len as i32})}
    let next_offset=prefix+len;
    let packet=buffer.get(prefix..next_offset).ok_or(Error::MissingBytes)?;
    let bad=Error::BadLen{got:len as i32};
    if len<20{
        let status=first_word(packet)? as i32;
        return Err(if status<0{Error::BadStatus{status:status.unsigned_abs()}}else{bad})
    }
    let body=if !padded{len}else if packet[..8]==[0;8]{
        // The unencrypted handshakes carry a payload length at offset 16.
        let data=first_word(&packet[16..])? as usize;
        if data>len-20 || data%4!=0 {return Err(bad)}
        20+data
    }else if len>=40{
        // auth_key_id (8) + msg_key (16) followed by complete AES blocks.
        len-(len-24)%16
    }else{return Err(bad)};
    if len-body>15{return Err(bad)}
    Ok(UnpackedOffset{data_range:prefix..prefix+body,next_offset})
}

#[cfg(test)]
mod tests{
    use super::*;
    fn sample()->MtProxy{
        let mut secret=vec![0xdd];
        secret.extend(0x40..0x50);
        MtProxy::with_nonce(2,&secret,std::array::from_fn(|i|i as u8))
    }

    #[test]
    fn encrypted_prefix_and_fragmented_replies(){
        // Computed separately with node:crypto, a deterministic test nonce and DC 2.
        let bytes="bdfe872b3f50ed0a045fba40f1feeec3f8ec95543c41530ee92836c456bce1db";
        let encrypted:Vec<_>=(0..bytes.len()).step_by(2).map(|i|u8::from_str_radix(&bytes[i..i+2],16).unwrap()).collect();
        let mut data=encrypted.clone();
        let mut mt=sample();
        assert_eq!(mt.first.unwrap()[56..],[0x67,0x80,0xdb,0x57,0xc4,0x08,0xc9,0x39]);
        for n in 0..data.len(){assert_eq!(mt.unpack(&mut data[..n]),Err(Error::MissingBytes))}
        let result=mt.unpack(&mut data).unwrap();
        assert_eq!(result.next_offset,32);
        assert_eq!(&data[result.data_range][20..],&[0xaa,0xbb,0xcc,0xdd]);
        let mut buf=DequeBuffer::with_capacity(256,8);
        buf.extend_back(&[1;24]);mt.pack(&mut buf);
        assert!((92..=107).contains(&buf.len()));
        buf.clear();buf.extend_back(&[1;24]);mt.pack(&mut buf);
        assert!((28..=43).contains(&buf.len()));
    }

    #[test]
    fn multiple_records_retain_tail_and_reject_hostile_lengths(){
        let mut mt=sample();
        let mut data=vec![];
        for n in 0..16u8{
            data.extend_from_slice(&(40u32+n as u32).to_le_bytes());
            data.extend([0xff;40]);
            data.extend(vec![0;n as usize]);
        }
        let mut reverse=std::array::from_fn(|i|i as u8);
        reverse.reverse();
        cipher(&reverse,&(0x40..0x50).collect::<Vec<u8>>()).apply_keystream(&mut data);
        for n in 0..16usize{
            let result=mt.unpack(&mut data).unwrap();
            assert_eq!(result.next_offset,44+n);
            assert_eq!(result.data_range,4..44);
            data.drain(..result.next_offset);
        }
        assert!(data.is_empty());
        assert_eq!(unpack(&[1,0x6c,0xfe,0xff,0xff],false),Err(Error::BadStatus{status:404}));
        assert!(matches!(unpack(&[0xff;4],true), Err(Error::BadLen{..})));
        assert!(matches!(unpack(&[127,1,0,0],false),Err(Error::BadLen{..})));
        let mut packet=vec![0;41];
        packet[0]=10;
        packet[1..].fill(0xff);
        assert_eq!(unpack(&packet,false).unwrap().data_range,1..41);
    }
}
