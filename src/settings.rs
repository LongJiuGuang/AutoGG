use crate::{devices, dsp::*};
use std::{fs, io};

#[derive(Default, Clone, Debug, PartialEq)]
pub struct Settings {
    pub input: String,
    pub cable: bool,
    pub params: Params,
    pub custom: Option<[i32; 11]>,
}

impl Settings {
    fn parse(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        let input = lines.next()?.to_owned();
        let cable = lines.next()?.parse().ok()?;
        let mut params = FLAT;
        let mut nums = lines.next()?.split_whitespace();
        for (i, v) in params.iter_mut().enumerate() {
            let n = nums.next()?.parse::<i32>().ok()?;
            *v = if i <= PRE {
                n.clamp(-12, 12)
            } else {
                n.clamp(0, 1)
            };
        }
        let custom = lines
            .next()
            .and_then(|line| {
                let mut values = [0; 11];
                let mut it = line.split_whitespace();
                for value in &mut values {
                    *value = it.next()?.parse::<i32>().ok()?.clamp(-12, 12);
                }
                Some(values)
            })
            .or_else(|| {
                let eq: [i32; 11] = params[..=PRE].try_into().ok()?;
                (!PRESETS.iter().any(|(_, v)| *v == eq)).then_some(eq)
            });
        Some(Self {
            input,
            cable,
            params,
            custom,
        })
    }
    pub fn read() -> Option<Self> {
        Self::parse(&fs::read_to_string(devices::folder().join("settings.txt")).ok()?)
    }
    fn encode(&self) -> String {
        let values = self.params.map(|n| n.to_string()).join(" ");
        let custom = self
            .custom
            .map(|v| v.map(|n| n.to_string()).join(" "))
            .unwrap_or_default();
        format!("{}\n{}\n{}\n{}\n", self.input, self.cable, values, custom)
    }
    pub fn save(&self) -> io::Result<()> {
        let root = devices::folder();
        fs::create_dir_all(&root)?;
        let tmp = root.join("settings.tmp");
        fs::write(&tmp, self.encode())?;
        fs::rename(tmp, root.join("settings.txt"))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parse_settings() {
        assert!(Settings::parse("abc\nfalse\n1 2").is_none());
        let s = Settings::parse("abc\r\ntrue\r\n-99 80 0 0 0 0 0 0 0 0 2 6 -1\n").unwrap();
        assert_eq!(s.params, [-12, 12, 0, 0, 0, 0, 0, 0, 0, 0, 2, 1, 0]);
        assert!(s.cable);
        assert_eq!(s.custom.unwrap()[0], -12);
    }
    #[test]
    fn custom_survives_switching_to_flat() {
        let mut s = Settings::default();
        assert_eq!(Settings::parse(&s.encode()), Some(s.clone()));
        s.custom = Some([4; 11]);
        assert_eq!(Settings::parse(&s.encode()), Some(s));
    }
}
