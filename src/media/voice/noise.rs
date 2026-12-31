//! Optional group call noise filter. The capture callback only downmixes
//! and queues samples. Processing and resampling happen off the audio thread.
use super::*;
use nnnoiseless::DenoiseState;
use tokio::sync::mpsc;

const BLOCK:usize=DenoiseState::FRAME_SIZE;

pub(crate) struct Filtered {
    _stream:Stream,
    frames:mpsc::Receiver<Vec<u8>>,
    pub device:Option<AudioDevice>,
}

impl Filtered{
    pub fn open(preferred:Option<&AudioDevice>)->Result<Self>{
        let device=resolve(true,preferred).context("Микрофон недоступен")?;
        let supported=device.default_input_config()?;
        let config=supported.config();
        let rate=config.sample_rate.0 as usize;
        ensure!(rate>0 && config.channels>0,"Формат микрофона недоступен");
        let (tx,mut rx)=mpsc::channel(6);
        let (out,frames)=mpsc::channel(6);
        let stream=match supported.sample_format(){
            SampleFormat::F32=>capture::<f32>(&device,&config,tx)?,
            SampleFormat::I16=>capture::<i16>(&device,&config,tx)?,
            SampleFormat::I32=>capture::<i32>(&device,&config,tx)?,
            SampleFormat::U16=>capture::<u16>(&device,&config,tx)?,
            _=>anyhow::bail!("Формат микрофона недоступен"),
        };
        std::thread::Builder::new().name("call-noise".into()).spawn(move||{
            let mut dsp=Filter::new(rate);
            while let Some(Some(pcm))=rx.blocking_recv(){
                if out.is_closed(){break;}
                dsp.feed(&pcm,|frame|{let _=out.try_send(frame);});
            }
        })?;
        stream.play()?;
        Ok(Self{device:preferred.cloned(),_stream:stream,frames})
    }
    pub async fn next(&mut self)->Option<Vec<u8>>{self.frames.recv().await}
}

fn capture<T>(device:&Device,config:&StreamConfig,tx:mpsc::Sender<Option<Vec<i16>>>)->Result<Stream>
where T:SizedSample,i16:FromSample<T>{
    let err=tx.clone();
    let channels=config.channels as usize;
    Ok(device.build_input_stream(config,move |data:&[T],_|{
        let Ok(slot)=tx.try_reserve() else{return;};
        let pcm=data.chunks_exact(channels).map(|chunk|{
            let total=chunk.iter().map(|sample|i64::from(sample.to_sample::<i16>())).sum::<i64>();
            (total/channels as i64) as i16
        }).collect();
        slot.send(Some(pcm));
    },move |_|{let _=err.try_send(None);},None)?)
}

struct Filter{
    state:Box<DenoiseState<'static>>,
    buffer:[f32;BLOCK],
    len:usize,
    rate:usize,
    phase:usize,
    prev:Option<i16>,
}
impl Filter {
    fn new(rate:usize)->Self{
        Self{state:DenoiseState::new(),buffer:[0.;BLOCK],len:0,rate,phase:0,prev:None}
    }
    fn feed(&mut self,pcm:&[i16],mut next:impl FnMut(Vec<u8>)){
        for &sample in pcm{
            let prev=self.prev.replace(sample).unwrap_or(sample);
            while self.phase<RATE {
                let t=self.phase as f32/RATE as f32;
                self.buffer[self.len]=f32::from(prev)*(1.-t)+f32::from(sample)*t;
                self.phase+=self.rate;
                self.len+=1;
                if self.len==BLOCK{
                    let mut out=[0.;BLOCK];
                    self.state.process_frame(&mut out,&self.buffer);
                    self.len=0;
                    next(out.into_iter().flat_map(|x|(x.round() as i16).to_le_bytes()).collect());
                }
            }
            self.phase-=RATE;
        }
    }
}

#[cfg(test)]
mod tests{
    use super::*;

    #[test]
    fn blocks_keep_rate_across_callbacks_and_reduce_stationary_noise(){
        for rate in [16000,44100,48000]{
            let mut filter=Filter::new(rate);
            let mut seed=34u32;
            let samples=(0..rate).map(|_|{
                seed=seed.wrapping_mul(1664525).wrapping_add(1013904223);
                ((seed>>16) as i16)/12
            }).collect::<Vec<_>>();
            let mut decoded=vec![];
            for chunk in samples.chunks(137){
                filter.feed(chunk,|frame|{
                    assert_eq!(frame.len(),BLOCK*2);
                    decoded.extend(frame.chunks_exact(2).map(|s|i16::from_le_bytes([s[0],s[1]])));
                });
            }
            assert_eq!(decoded.len(),RATE);
            let mean=|data:&[i16]|data.iter().map(|v|f64::from(*v).abs()).sum::<f64>()/data.len() as f64;
            assert!(mean(&decoded[RATE/2..])<mean(&samples)*0.7);
        }
    }
}
