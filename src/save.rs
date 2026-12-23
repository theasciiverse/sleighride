//! Records and settings, in the player's state folder:
//! `$XDG_STATE_HOME/sleighride`, else `~/.local/state/sleighride` (Linux),
//! `~/Library/Application Support/sleighride` (macOS),
//! `%LocalAppData%\sleighride` (Windows). `SLEIGHRIDE_STATE` overrides it.
//!
//! One plain-text file, `save`, of `key=value` lines: the last racer, course
//! and rivals, sound and music, and per course the best lap and best race
//! (`lap Frozen Lake=43.21 Bob`), and per cup the best place
//! (`cup Normal The Ice Cup=1`). Lines that make no sense are skipped.

use std::path::PathBuf;

fn dir() -> Option<PathBuf> {
    // tests never touch the player's own folder
    if cfg!(test) {
        return None;
    }
    let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    if let Some(d) = env("SLEIGHRIDE_STATE") {
        return Some(d);
    }
    let base = if cfg!(windows) {
        env("LOCALAPPDATA")
    } else if cfg!(target_os = "macos") {
        env("HOME").map(|h| h.join("Library/Application Support"))
    } else {
        env("XDG_STATE_HOME").or_else(|| env("HOME").map(|h| h.join(".local/state")))
    };
    Some(base?.join("sleighride"))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Lap,
    Race,
}

/// The best time over one lap, or one whole race, of a course.
#[derive(Clone, PartialEq, Debug)]
pub struct Best {
    pub kind: Kind,
    pub course: String,
    pub time: f32,
    pub racer: String,
}

/// How a time compares with the record.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Verdict {
    /// The first time set here.
    First,
    /// Faster than the record.
    Beaten,
    Slower,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Save {
    pub racer: String,
    pub course: String,
    pub rivals: String,
    pub sound: bool,
    pub music: bool,
    pub best: Vec<Best>,
    /// The best place in each cup, by its rivals: (cup, rivals, place).
    pub cups: Vec<(String, String, u8)>,
}

impl Default for Save {
    fn default() -> Self {
        Save { racer: String::new(), course: String::new(), rivals: String::new(), sound: true, music: true, best: Vec::new(), cups: Vec::new() }
    }
}

impl Save {
    pub fn load() -> Save {
        dir().and_then(|d| std::fs::read_to_string(d.join("save")).ok()).map_or_else(Save::default, |t| Save::parse(&t))
    }

    /// Write it out, through a second file so a crash never leaves half a
    /// save. Failing to save never stops the game.
    pub fn store(&self) {
        let Some(d) = dir() else { return };
        let (new, file) = (d.join("save.new"), d.join("save"));
        match std::fs::create_dir_all(&d).and_then(|_| std::fs::write(&new, self.format())).and_then(|_| std::fs::rename(&new, &file)) {
            Ok(()) => log::info!("saved {}", file.display()),
            Err(e) => log::warn!("not saved to {}: {e}", file.display()),
        }
    }

    fn parse(text: &str) -> Save {
        let mut s = Save::default();
        for (key, value) in text.lines().filter_map(|l| l.split_once('=')) {
            match key {
                "racer" => s.racer = value.into(),
                "course" => s.course = value.into(),
                "rivals" => s.rivals = value.into(),
                "sound" => s.sound = value != "off",
                "music" => s.music = value != "off",
                _ => {
                    let Some((kind, course)) = key.split_once(' ') else { continue };
                    if kind == "cup" {
                        if let (Some((rivals, cup)), Ok(place)) = (course.split_once(' '), value.parse::<u8>()) {
                            if place > 0 {
                                s.cup_done(cup, rivals, place);
                            }
                        }
                        continue;
                    }
                    let kind = match kind {
                        "lap" => Kind::Lap,
                        "race" => Kind::Race,
                        _ => continue,
                    };
                    let Some((time, racer)) = value.split_once(' ') else { continue };
                    let Some(time) = time.parse::<f32>().ok().filter(|t| t.is_finite() && *t > 0.0) else { continue };
                    s.record(kind, course, time, racer);
                }
            }
        }
        s
    }

    fn format(&self) -> String {
        let on = |b: bool| if b { "on" } else { "off" };
        let mut t = format!("racer={}\ncourse={}\nrivals={}\nsound={}\nmusic={}\n", self.racer, self.course, self.rivals, on(self.sound), on(self.music));
        for b in &self.best {
            let kind = if b.kind == Kind::Lap { "lap" } else { "race" };
            t += &format!("{kind} {}={:.3} {}\n", b.course, b.time, b.racer);
        }
        for (cup, rivals, place) in &self.cups {
            t += &format!("cup {rivals} {cup}={place}\n");
        }
        t
    }

    pub fn cup_place(&self, cup: &str, rivals: &str) -> Option<u8> {
        self.cups.iter().find(|c| c.0 == cup && c.1 == rivals).map(|c| c.2)
    }

    /// Keep a place in a cup if it is the best yet.
    pub fn cup_done(&mut self, cup: &str, rivals: &str, place: u8) {
        match self.cups.iter_mut().find(|c| c.0 == cup && c.1 == rivals) {
            Some(c) => c.2 = c.2.min(place),
            None => self.cups.push((cup.into(), rivals.into(), place)),
        }
    }

    pub fn best(&self, kind: Kind, course: &str) -> Option<&Best> {
        self.best.iter().find(|b| b.kind == kind && b.course == course)
    }

    /// Hold a time against the record, and keep it if it is better.
    pub fn record(&mut self, kind: Kind, course: &str, time: f32, racer: &str) -> Verdict {
        match self.best.iter_mut().find(|b| b.kind == kind && b.course == course) {
            Some(b) if time < b.time => {
                b.time = time;
                b.racer = racer.into();
                Verdict::Beaten
            }
            Some(_) => Verdict::Slower,
            None => {
                self.best.push(Best { kind, course: course.into(), time, racer: racer.into() });
                Verdict::First
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_faster_time_takes_the_record() {
        let mut s = Save::default();
        assert_eq!(s.record(Kind::Lap, "Eggnogg", 45.0, "Bob"), Verdict::First);
        assert_eq!(s.record(Kind::Lap, "Eggnogg", 46.0, "Pip"), Verdict::Slower);
        assert_eq!(s.record(Kind::Lap, "Eggnogg", 44.0, "Pip"), Verdict::Beaten);
        assert_eq!(s.record(Kind::Race, "Eggnogg", 140.0, "Bob"), Verdict::First, "races apart from laps");
        let b = s.best(Kind::Lap, "Eggnogg").unwrap();
        assert_eq!((b.time, b.racer.as_str()), (44.0, "Pip"));
        assert!(s.best(Kind::Lap, "Thin Ice").is_none());
    }

    #[test]
    fn a_save_reads_back_as_written_and_shrugs_off_nonsense() {
        let mut s = Save { racer: "Befana".into(), course: "The Night Market".into(), rivals: "Hard".into(), music: false, ..Save::default() };
        s.record(Kind::Lap, "The Night Market", 43.25, "Befana");
        s.record(Kind::Race, "The Night Market", 133.5, "Befana");
        s.cup_done("The Ice Cup", "Hard", 3);
        s.cup_done("The Ice Cup", "Hard", 2);
        s.cup_done("The Ice Cup", "Hard", 5);
        assert_eq!((s.cup_place("The Ice Cup", "Hard"), s.cup_place("The Ice Cup", "Easy")), (Some(2), None));
        assert_eq!(Save::parse(&s.format()), s);
        let odd = format!("{}\nlap Eggnogg=NaN Bob\nlap Eggnogg=-3 Bob\nlap\n===\nrace Eggnogg=\n", s.format());
        assert_eq!(Save::parse(&odd), s);
        assert_eq!(Save::parse(""), Save::default());
    }
}
