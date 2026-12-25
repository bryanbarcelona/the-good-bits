//! Naming the city a picture was taken in, without going online.
//!
//! `scripts/update_cities.py` builds the list from GeoNames (CC BY 4.0).

/// One city per line, largest first: name, latitude, longitude.
const CITIES: &str = include_str!("cities.tsv");

/// Within this distance, the largest city wins over a closer suburb.
const REACH_KM: f64 = 30.0;
/// Beyond this there is no honest name to give.
const LIMIT_KM: f64 = 100.0;

/// Good enough at city scale: the earth treated as flat around `from`.
fn kilometres(from: (f64, f64), to: (f64, f64)) -> f64 {
    let north = to.0 - from.0;
    let east = (to.1 - from.1 + 540.0).rem_euclid(360.0) - 180.0;
    111.2 * north.hypot(east * from.0.to_radians().cos())
}

/// The city a latitude and longitude belong to.
pub fn city(at: (f64, f64)) -> Option<&'static str> {
    let mut nearest: Option<(f64, &str)> = None;
    for line in CITIES.lines() {
        let mut fields = line.split('\t');
        let (Some(name), Some(lat), Some(lon)) = (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let (Ok(lat), Ok(lon)) = (lat.parse(), lon.parse()) else {
            continue;
        };
        let away = kilometres(at, (lat, lon));
        if away <= REACH_KM {
            return Some(name);
        }
        if away <= LIMIT_KM && nearest.is_none_or(|(best, _)| away < best) {
            nearest = Some((away, name));
        }
    }
    nearest.map(|(_, name)| name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_city_rather_than_the_district() {
        assert_eq!(city((35.6595, 139.7005)), Some("Tokyo"));
        assert_eq!(city((34.0195, -118.4912)), Some("Los Angeles"));
        assert_eq!(city((51.5007, -0.1246)), Some("London"));
        // The middle of the Pacific has no city.
        assert_eq!(city((-30.0, -130.0)), None);
    }
}
