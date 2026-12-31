//! Decode the desktop message sounds and call cues into the same 48 kHz
//! mono stream used by voice playback. Cloud ringtones have a stricter limit.
use super::voice::{self, AudioDevice, Playback};
use anyhow::{Context,Result,ensure};
use std::{io::Cursor, sync::{mpsc,Arc,OnceLock},time::Duration};
use symphonia::core::{audio::SampleBuffer, io::MediaSourceStream, probe::Hint};

pub(crate) fn mp3(bytes:&[u8], max_seconds:usize)->Result<Vec<i16>>{
    let input=MediaSourceStream::new(Box::new(Cursor::new(bytes.to_vec())),Default::default());
        let options=symphonia::core::formats::FormatOptions{enable_gapless:true,..Default::default()};
        let mut mp3=symphonia::default::get_probe().format(Hint::new().with_extension("mp3"),input,&options,&Default::default())?.format;
        let track=mp3.default_track().context("В файле нет звука")?;
        let mut decoder=symphonia::default::get_codecs().make(&track.codec_params,&Default::default())?;
        let mut pcm=Vec::new();
        let mut rate=0;
        while let Ok(packet)=mp3.next_packet(){
            let samples=decoder.decode(&packet)?;
            let spec=*samples.spec();
            let channels=spec.channels.count();
            ensure!(channels>0 && spec.rate>0,"Некорректный формат звука");
            let hz=spec.rate as usize;
        ensure!(hz<=192000 && (rate==0 || rate==hz) && pcm.len()+samples.frames()<=max_seconds*hz,"Некорректная длина звукового файла");
        rate=hz;
            let mut buf=SampleBuffer::<i16>::new(samples.capacity() as u64,spec);
            buf.copy_interleaved_ref(samples);
            pcm.extend(buf.samples().chunks_exact(channels).map(|frame|{
                (frame.iter().map(|&v|i32::from(v)).sum::<i32>() / channels as i32) as i16
            }));
        }
        ensure!(!pcm.is_empty(),"Пустой звуковой файл");
        let result=if rate==voice::RATE{pcm}else{voice::resample(&pcm,rate,voice::RATE)};

    Ok(result)
}

pub(crate) fn default_pcm()->Result<Arc<[i16]>> {
    static CUE:OnceLock<Arc<[i16]>>=OnceLock::new();
    if let Some(cue)=CUE.get(){return Ok(cue.clone())}
    let pcm=mp3(include_bytes!("../../.upstream/AyuGramDesktop/Telegram/Resources/sounds/msg_incoming.mp3"),10)?;
    Ok(CUE.get_or_init(||Arc::from(pcm)).clone())
}

pub(crate) fn ringtone(bytes:&[u8])->Result<Arc<[i16]>>{
    let pcm=if bytes.starts_with(b"OggS"){voice::decode(bytes)?}else{mp3(bytes,30)?};
    ensure!(pcm.len()<=30*voice::RATE && !pcm.is_empty(),"Неподдерживаемая длина звука");
    Ok(Arc::from(pcm))
}

fn scaled(pcm:&[i16],level:u8)->Vec<i16>{
    let level=i32::from(level.min(100));
    pcm.iter().map(|&s|(i32::from(s)*level/100) as i16).collect()
}

/// Dropping the handle stops playback, including on logout and passcode lock.
#[derive(Default)]
pub(crate) struct Player(Option<mpsc::Sender<()>>);
impl Player{
    pub(crate) fn stop(&mut self){self.0.take();}
    pub(crate) fn play(&mut self, pcm:Arc<[i16]>, level:u8, device:Option<AudioDevice>){
        self.stop();
        if level==0||pcm.is_empty()||cfg!(test){return}
        let (tx,rx)=mpsc::channel();
        let started=std::thread::Builder::new().name("notification-audio".into()).spawn(move||{
            let pcm=scaled(&pcm,level);
            if !matches!(rx.try_recv(),Err(mpsc::TryRecvError::Empty)){return;}
            let Ok(sound)=Playback::start(pcm,device.as_ref()) else{return};
            while sound.playing()&&matches!(rx.recv_timeout(Duration::from_millis(60)),Err(mpsc::RecvTimeoutError::Timeout)){}
        });
        if started.is_ok(){self.0=Some(tx);}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn incoming_track_supports_all_volume_levels_without_a_device(){
        let pcm=default_pcm().unwrap();
        assert!(pcm.iter().any(|v|v.unsigned_abs()>200));
        assert!(Arc::ptr_eq(&pcm,&default_pcm().unwrap()));
        assert_eq!(scaled(&pcm,100),&*pcm);
        assert_eq!(scaled(&[i16::MIN,0,i16::MAX],50),[-16384,0,16383]);
        assert!(scaled(&pcm,0).iter().all(|v|*v==0));
        assert!(ringtone(b"not an audio file").is_err());
        assert!(mp3(include_bytes!("../../.upstream/AyuGramDesktop/Telegram/Resources/sounds/msg_incoming.mp3"),0).is_err());
    }
}
