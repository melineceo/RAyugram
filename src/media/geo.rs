use grammers_tl_types as tl;
use serde::{Deserialize, Deserializer, Serialize};

pub const MAP_WIDTH: i32 = 320;
pub const MAP_HEIGHT: i32 = 240;
pub const MAP_ZOOM: i32 = 13;
pub const MAP_SCALE: i32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct GeoPoint {
    latitude: f64,
    longitude: f64,
    access_hash: i64,
}

impl GeoPoint {
    pub fn new(latitude: f64, longitude: f64, access_hash: i64) -> Option<Self> {
        (latitude.is_finite()
            && longitude.is_finite()
            && (-90.0..=90.0).contains(&latitude)
            && (-180.0..=180.0).contains(&longitude))
        .then_some(Self {
            latitude,
            longitude,
            access_hash,
        })
    }

    pub fn from_raw(raw: &tl::types::GeoPoint) -> Option<Self> {
        Self::new(raw.lat, raw.long, raw.access_hash)
    }

    pub fn latitude(self) -> f64 {
        self.latitude
    }

    pub fn longitude(self) -> f64 {
        self.longitude
    }

    pub fn access_hash(self) -> i64 {
        self.access_hash
    }

    pub fn map_url(self) -> String {
        let latitude = format!("{:.6}", self.latitude);
        let longitude = format!("{:.6}", self.longitude);
        let coordinates = format!("{latitude},{longitude}");
        format!("https://maps.google.com/maps?q={coordinates}&ll={coordinates}&z=16")
    }

    pub fn preview_id(self) -> i64 {
        let mut hash = 0xcbf29ce484222325_u64;
        for value in [self.latitude.to_bits(), self.longitude.to_bits()] {
            for byte in value.to_le_bytes() {
                hash ^= u64::from(byte);
                hash = hash.wrapping_mul(0x100000001b3);
            }
        }
        (hash & i64::MAX as u64) as i64
    }
}

#[derive(Deserialize)]
struct GeoPointFields {
    latitude: f64,
    longitude: f64,
    access_hash: i64,
}

impl<'de> Deserialize<'de> for GeoPoint {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let fields = GeoPointFields::deserialize(deserializer)?;
        Self::new(fields.latitude, fields.longitude, fields.access_hash)
            .ok_or_else(|| serde::de::Error::custom("invalid geographic coordinates"))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GeoPreview {
    pub point: GeoPoint,
    pub title: Option<String>,
    pub address: Option<String>,
}

impl GeoPreview {
    pub fn new(point: GeoPoint, title: Option<String>, address: Option<String>) -> Self {
        let nonempty = |value: Option<String>| value.filter(|value| !value.is_empty());
        Self {
            point,
            title: nonempty(title),
            address: nonempty(address),
        }
    }

    pub fn map_url(&self) -> String {
        self.point.map_url()
    }
}
