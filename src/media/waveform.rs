pub const WAVEFORM_BITS: u32 = 5;
pub const WAVEFORM_MAX_VALUE: u8 = 31;
pub const DEFAULT_WAVEFORM_SAMPLES: usize = 100;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Waveform {
    samples: Vec<u8>,
    max: u8,
}

impl Waveform {
    pub fn decode(encoded: &[u8]) -> Self {
        let Some(bits) = encoded.len().checked_mul(8) else {
            return Self::default();
        };
        let count = bits / WAVEFORM_BITS as usize;
        if count == 0 {
            return Self::default();
        }
        let mut samples = Vec::with_capacity(count);
        for index in 0..count {
            let bit = index * WAVEFORM_BITS as usize;
            let byte = bit / 8;
            let shift = bit % 8;
            let mut value = u16::from(encoded[byte]) >> shift;
            if shift > 3 && byte + 1 < encoded.len() {
                value |= u16::from(encoded[byte + 1]) << (8 - shift);
            }
            samples.push((value as u8) & WAVEFORM_MAX_VALUE);
        }
        let max = samples.iter().copied().max().unwrap_or(0);
        Self { samples, max }
    }

    pub fn from_samples(samples: Vec<u8>) -> Option<Self> {
        if samples.iter().any(|sample| *sample > WAVEFORM_MAX_VALUE) {
            return None;
        }
        let max = samples.iter().copied().max().unwrap_or(0);
        Some(Self { samples, max })
    }

    pub fn encode(&self) -> Vec<u8> {
        let Some(bits) = self.samples.len().checked_mul(WAVEFORM_BITS as usize) else {
            return Vec::new();
        };
        let mut encoded = vec![0_u8; bits.div_ceil(8)];
        for (index, sample) in self.samples.iter().copied().enumerate() {
            let bit = index * WAVEFORM_BITS as usize;
            let byte = bit / 8;
            let shift = bit % 8;
            let value = u16::from(sample & WAVEFORM_MAX_VALUE) << shift;
            encoded[byte] |= value as u8;
            if shift > 3 && byte + 1 < encoded.len() {
                encoded[byte + 1] |= (value >> 8) as u8;
            }
        }
        encoded
    }

    pub fn samples(&self) -> &[u8] {
        &self.samples
    }

    pub fn max(&self) -> u8 {
        self.max
    }

    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }

    pub fn normalized(&self, index: usize) -> Option<f32> {
        let sample = f32::from(*self.samples.get(index)?);
        Some(sample / f32::from(self.max.max(1)))
    }

    pub fn resample_max(&self, count: usize) -> Self {
        if count == 0 || self.samples.is_empty() {
            return Self::default();
        }
        if count >= self.samples.len() {
            return self.clone();
        }
        let mut result = Vec::with_capacity(count);
        for index in 0..count {
            let from = index * self.samples.len() / count;
            let till = (index + 1) * self.samples.len() / count;
            let peak = self.samples[from..till.max(from + 1)]
                .iter()
                .copied()
                .max()
                .unwrap_or(0);
            result.push(peak);
        }
        Self::from_samples(result).unwrap_or_default()
    }
}
