//! Screens and the HUD around a race.
//!
//! The title (splash) screen runs a race on autopilot behind the logo, with
//! the racers turning on a showcase and a course picker. A race runs the
//! countdown, three laps and a results card; after the finish the autopilot
//! takes the sleigh round a cool-down lap.

use crate::audio::{self, Music, Sfx};
use crate::input::{Cmd, Input};
use crate::netplay::{Heard, Link};
use crate::kart::{Controls, Event, DT};
use crate::model::{Model, Pose, FRAMES};
use crate::race::{Item, Note, Race, COUNTDOWN, ITEMS, LAPS};
use crate::render::{self, accent_style, big_text, big_text_at, big_width, panel_style, put_text, Camera, Canvas, Particle, Rgb, Scene};
use crate::cup::{self, Run, CUPS};
use crate::roster::{ROSTER, SANTA_COLOUR};
use crate::save::{Kind, Save, Verdict};
use crate::track::{courses, Surface};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::Frame;
use std::sync::OnceLock;
use std::time::Instant;

/// The name on the splash screen.
pub const TITLE: &str = "SLEIGHRIDE";

/// The intro's captions, one per comic panel: short and punchy.
const CAPTIONS: [&str; crate::story::PANELS] = [
    "SECOND DAY OF CHRISTMAS. SANTA'S OUT COLD.",
    "THE ELVES FOUND THE KEYS!",
    "SANTA'S AWAKE. THE LEADER GETS A CLIP ROUND THE EAR!",
];

/// Under the title, in the pixel lettering: the tagline and Santa's mood,
/// told in fewer words the smaller the window. The first that fits is used.
const TAGLINES: [(&str, &str); 5] = [
    ("SECOND DAY OF CHRISTMAS. SANTA'S ASLEEP.|THE ELVES HAVE FOUND THE KEYS.", "HE IS NOT GOING TO BE HAPPY."),
    ("SECOND DAY OF CHRISTMAS.|SANTA'S ASLEEP. THE ELVES|HAVE FOUND THE KEYS.", "HE IS NOT GOING|TO BE HAPPY."),
    ("SECOND DAY OF CHRISTMAS.|SANTA'S ASLEEP.|THE ELVES HAVE THE KEYS.", "HE WON'T BE HAPPY."),
    ("SANTA'S ASLEEP.|THE ELVES HAVE|THE KEYS.", ""),
    ("", ""),
];
/// Rows the key hints take along the bottom of the title page.
const TITLE_HINTS: i32 = 4;

/// Difficulty: its name and the rivals' pace (a share of their top speed).
/// The rivals drift perfectly, so at full pace they are a hard race; a
/// little slower gives a person a fair one.
pub const DIFFICULTY: [(&str, f32); 3] = [("Easy", 0.93), ("Normal", 0.96), ("Hard", 1.0)];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    Title,
    /// Why Santa is after you; once per run, before the racer choice.
    Story,
    /// Choose your racer.
    Select,
    /// Racing together: host a race, or join one found on the network.
    Net,
    /// Choosing a cup, or a single race.
    Cup,
    /// The points between a cup's races, and the podium after the last.
    Standings,
    /// Choose the course, previewed live behind the page.
    Course,
    Race,
}


pub struct Game {
    pub phase: Phase,
    pub course: usize,
    /// Roster index of the racer the player drives.
    pub pick: usize,
    /// Index into DIFFICULTY.
    pub level: usize,
    /// Racing with others over the network: hosting, joined, or looking.
    pub link: Option<Box<Link>>,
    /// The intro comic has been shown this run.
    story_seen: bool,
    /// Sounds to play, with volume; the main loop takes them each frame.
    pub sounds: Vec<(Sfx, f32)>,
    /// Mute and music toggles for the main loop.
    pub audio_cmds: Vec<Cmd>,
    /// The countdown number last shown, and the player's laps done, so
    /// each sounds once.
    last_count: i32,
    last_laps: usize,
    pub race: Race,
    birds: crate::birds::Birds,
    cam: Camera,
    particles: Vec<Particle>,
    pub paused: bool,
    help: bool,
    pub exit: bool,
    /// A short message in the middle of the screen, how long it stays, its
    /// colour.
    flash: Option<(String, f32, Rgb)>,
    /// Seconds on this screen.
    t: f32,
    seed: u32,
    /// Records and settings, kept between runs.
    pub save: Save,
    /// This race set a new best lap, a new best race.
    new_best: (bool, bool),
    /// The cup being raced, if this isn't a single race.
    run: Option<Run>,
    /// The cup page's choice; one past the last cup is a single race.
    cup_pick: usize,
    /// The course last picked for a single race.
    single: usize,
    coach: Coach,
    /// What others call the player in network races.
    pub name: String,
    /// The title page's choice: alone, or together over the network.
    together: bool,
    /// The network page: the line picked (0 hosts), and word of what went
    /// wrong.
    net_row: usize,
    notice: Option<String>,
}

/// How long a host waits for others to finish before Enter goes on without
/// them, in seconds.
const PATIENCE: f32 = 30.0;

/// What a newcomer has done so far this race, for the hints.
#[derive(Default)]
struct Coach {
    /// Seconds in deep snow, and seconds standing still, without a break.
    powder: f32,
    idle: f32,
    drifted: bool,
    got_item: bool,
    used_item: bool,
}

pub fn fmt_time(t: f32) -> String {
    let m = (t / 60.0) as u32;
    let s = t - m as f32 * 60.0;
    format!("{m}:{s:05.2}")
}

fn ordinal(n: u8) -> String {
    let suffix = match n {
        1 => "ST",
        2 => "ND",
        3 => "RD",
        _ => "TH",
    };
    format!("{n}{suffix}")
}

/// Where each comic caption goes on a terminal `cols` x `rows`: its top
/// left cell and its lines, wrapped to fit its panel.
pub fn caption_layout(cols: usize, rows: usize) -> Vec<(u16, u16, Vec<String>)> {
    let spots = crate::story::caption_spots(cols, rows * 2);
    spots
        .iter()
        .enumerate()
        .map(|(k, &(x0, y0, wide))| {
            let width = (wide.max(10) as usize).min(30);
            let mut lines: Vec<String> = vec![String::new()];
            for word in CAPTIONS[k].split(' ') {
                let last = lines.last_mut().unwrap();
                if !last.is_empty() && last.chars().count() + 1 + word.chars().count() > width {
                    lines.push(word.to_string());
                } else {
                    if !last.is_empty() {
                        last.push(' ');
                    }
                    last.push_str(word);
                }
            }
            // the middle caption sits flush against the far gutter, clear
            // of the SNORE! bursting over the near one
            let longest = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0) as i32;
            let x0 = if k == 1 { x0 + width as i32 - longest - 2 } else { x0 };
            (x0.max(1) as u16, (y0 / 2) as u16 + 1, lines)
        })
        .collect()
}

/// The caption boxes in canvas pixels (x0, x1, y0, y1): a cell is one
/// pixel across and two down.
pub fn caption_boxes(cols: usize, rows: usize) -> Vec<(f32, f32, f32, f32)> {
    caption_layout(cols, rows)
        .iter()
        .map(|(x0, y0, lines)| {
            let w = lines.iter().map(|l| l.chars().count() + 2).max().unwrap_or(0) as f32;
            (*x0 as f32, *x0 as f32 + w, *y0 as f32 * 2.0, (*y0 as f32 + lines.len() as f32) * 2.0)
        })
        .collect()
}

impl Game {
    pub fn new(phase: Phase, course: usize, pick: usize, level: usize) -> Game {
        Game::build(phase, course, pick, level, &[pick])
    }

    /// A game whose race (if `phase` is Race) has `humans` driven by
    /// people; menus run an all-autopilot race behind them.
    fn build(phase: Phase, course: usize, pick: usize, level: usize, humans: &[usize]) -> Game {
        let seed = 0x5EED ^ (course as u32 + 1) * 7919;
        let humans: &[usize] = if phase == Phase::Race { humans } else { &[] };
        let mut race = Race::with_humans((courses()[course].1)(), humans, seed);
        race.rival_pace = DIFFICULTY[level].1;
        let cam = Camera::behind(&race.racers[pick].kart);
        let birds = crate::birds::Birds::new(&race.track);
        let mut g = Game { phase, course, pick, level, link: None, story_seen: false, sounds: Vec::new(), audio_cmds: Vec::new(), last_count: 4, last_laps: 0, birds, race, cam, particles: Vec::new(), paused: false, help: false, exit: false, flash: None, t: 0.0, seed: seed | 1, save: Save::default(), new_best: (false, false), run: None, cup_pick: 0, single: course, coach: Coach::default(), name: "elf".into(), together: false, net_row: 0, notice: None };
        if phase != Phase::Race {
            // start the attract race already under way
            for _ in 0..(8.0 / DT) as usize {
                g.step_race(Controls::default());
            }
            g.sounds.clear();
        }
        g
    }

    fn switch(&mut self, p: Phase, course: usize, input: &mut Input) {
        if !matches!(p, Phase::Race | Phase::Standings) {
            self.run = None;
        }
        if p == Phase::Course || p == Phase::Race && self.run.is_none() {
            self.single = course;
        }
        log::info!("phase {:?} -> {p:?} on {} as {}, {}", self.phase, courses()[course].0, ROSTER[self.pick].name, DIFFICULTY[self.level].0);
        let mut link = self.link.take();
        let humans = match link.as_deref_mut() {
            Some(Link::Host(h)) => {
                if p == Phase::Race {
                    h.race_no += 1;
                    h.hurry();
                }
                h.humans(self.pick)
            }
            _ => vec![self.pick],
        };
        self.rebuild(p, course, self.pick, &humans, link);
        input.clear();
        if p == Phase::Race {
            self.remember();
        }
    }

    /// A fresh game in phase `p`, keeping what lasts across screens.
    fn rebuild(&mut self, p: Phase, course: usize, pick: usize, humans: &[usize], link: Option<Box<Link>>) {
        let seen = self.story_seen;
        let sounds = std::mem::take(&mut self.sounds);
        let audio_cmds = std::mem::take(&mut self.audio_cmds);
        let save = std::mem::take(&mut self.save);
        let (run, cup_pick, single) = (self.run.take(), self.cup_pick, self.single);
        let (name, together) = (std::mem::take(&mut self.name), self.together);
        *self = Game::build(p, course, pick, self.level, humans);
        self.story_seen = seen;
        self.sounds = sounds;
        self.audio_cmds = audio_cmds;
        self.save = save;
        (self.run, self.cup_pick, self.single) = (run, cup_pick, single);
        (self.name, self.together) = (name, together);
        self.link = link;
    }

    /// Keep the racer, course and rivals for the next run.
    fn remember(&mut self) {
        let old = self.save.clone();
        self.save.racer = ROSTER[self.pick].name.into();
        self.save.course = courses()[self.single].0.into();
        self.save.rivals = DIFFICULTY[self.level].0.into();
        if self.save != old {
            self.save.store();
        }
    }

    /// To the cup page, with the course its choice starts on behind it.
    fn cup_page(&mut self, pick: usize, input: &mut Input) {
        self.cup_pick = pick % (CUPS.len() + 1);
        let course = CUPS.get(self.cup_pick).map_or(self.single, |c| cup::course_index(c.courses[0]));
        self.switch(Phase::Cup, course, input);
    }

    /// The player has seen a cup race's results: hand out the points and
    /// show the standings.
    fn score_race(&mut self) {
        let Some(run) = &mut self.run else { return };
        run.score(self.race.racers.iter().map(|r| (r.who, r.place)));
        log::info!("{} after {} races: {:?}", run.cup().name, run.done, run.points);
        self.show_standings();
    }

    /// The standings are in: show them, and after the last race keep the
    /// place.
    fn show_standings(&mut self) {
        let Some(run) = &self.run else { return };
        let (over, name, place) = (run.over(), run.cup().name, run.place_of(self.pick));
        if over {
            self.save.cup_done(name, DIFFICULTY[self.level].0, place);
            self.save.store();
            self.sounds.push((if place <= 3 { Sfx::Fanfare } else { Sfx::Finish }, 1.0));
        }
        self.screen(Phase::Standings);
        if let Some(Link::Host(h)) = self.link.as_deref_mut() {
            h.hurry();
        }
    }

    /// Hold the player's latest lap, and the race once it is over, against
    /// the records.
    fn keep_times(&mut self, me: usize) {
        if self.race.autopilot {
            return;
        }
        let p = &self.race.racers[me];
        let (lap, finished) = (p.lap_times.last().copied(), p.finished);
        let (course, racer) = (self.race.track.name, ROSTER[p.who].name);
        let mut kept = false;
        if let Some(t) = lap {
            let v = self.save.record(Kind::Lap, course, t, racer);
            log::info!("lap {t:.2}: {v:?}");
            kept |= v != Verdict::Slower;
            if v == Verdict::Beaten {
                self.new_best.0 = true;
                self.flash = Some(("LAP RECORD!".into(), 1.6, (120, 240, 170)));
            }
        }
        if let Some(t) = finished {
            let v = self.save.record(Kind::Race, course, t, racer);
            log::info!("race {t:.2}: {v:?}");
            kept |= v != Verdict::Slower;
            self.new_best.1 = v == Verdict::Beaten;
        }
        if kept {
            self.save.store();
        }
    }

    fn hosting(&self) -> bool {
        matches!(self.link.as_deref(), Some(Link::Host(_)))
    }

    fn guesting(&self) -> bool {
        matches!(self.link.as_deref(), Some(Link::Guest(_)))
    }

    /// Between the title and the racer choice: same race behind, new screen.
    fn screen(&mut self, p: Phase) {
        log::info!("phase {:?} -> {p:?}", self.phase);
        self.phase = p;
        self.t = 0.0;
    }

    fn rand(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        (self.seed & 0xffff) as f32 / 65535.0
    }

    /// The racer the camera follows: the player, or their pick on the menus.
    fn me(&self) -> usize {
        // racers are in roster order, so a racer's index is who it is
        self.pick
    }

    pub fn tick(&mut self, input: &mut Input) {
        if self.link.is_some() && self.net_tick(input) {
            return;
        }
        let cmds = std::mem::take(&mut input.cmds);
        let n = courses().len();
        let (hosting, guesting) = (self.hosting(), self.guesting());
        for c in cmds {
            log::debug!("cmd {c:?}");
            // a guest picks a racer; the host decides the rest
            if guesting {
                match (self.phase, c) {
                    (Phase::Select | Phase::Standings, Cmd::Confirm) => continue,
                    _ => {}
                }
            }
            if hosting && matches!((self.phase, c), (Phase::Race, Cmd::Pause)) {
                continue;
            }
            if self.phase != Phase::Race && matches!(c, Cmd::Left | Cmd::Right | Cmd::Up | Cmd::Down | Cmd::Confirm) {
                self.sounds.push((Sfx::Click, 0.8));
            }
            match (self.phase, c) {
                (_, Cmd::Mute) | (_, Cmd::Music) => self.audio_cmds.push(c),
                (_, Cmd::Exit) => self.exit = true,
                (_, Cmd::Help) => self.help = !self.help,
                (_, Cmd::Back) | (_, Cmd::Confirm) if self.help => self.help = false,
                (Phase::Title, Cmd::Left | Cmd::Right) => self.together = !self.together,
                (Phase::Net, Cmd::Back) => {
                    // from a call in progress back to the list, then the title
                    if self.guesting() {
                        return self.browse(None);
                    }
                    self.link = None;
                    self.screen(Phase::Title);
                }
                (Phase::Net, Cmd::Up) => self.net_row = self.net_row.saturating_sub(1),
                (Phase::Net, Cmd::Down) => self.net_row += 1,
                (Phase::Net, Cmd::Confirm) => {
                    let Some(Link::Browse(b)) = self.link.as_deref() else { continue };
                    match self.net_row.checked_sub(1).and_then(|i| b.found.get(i)).map(|f| f.addr()) {
                        Some(addr) => self.join(addr),
                        None => self.host(),
                    }
                    return;
                }
                (Phase::Title, Cmd::Confirm) if !self.story_seen => self.screen(Phase::Story),
                (Phase::Title, Cmd::Confirm) => return self.after_story(),
                (Phase::Story, Cmd::Confirm) => {
                    if !crate::story::comic_done(self.t) {
                        // show the whole page at once
                        self.t = 30.0;
                    } else {
                        return self.after_story();
                    }
                }
                (Phase::Story, Cmd::Back) => return self.after_story(),
                (Phase::Title, Cmd::Back) => self.exit = true,
                (Phase::Select, Cmd::Confirm) => return self.cup_page(self.cup_pick, input),
                (Phase::Cup, Cmd::Left) => return self.cup_page(self.cup_pick + CUPS.len(), input),
                (Phase::Cup, Cmd::Right) => return self.cup_page(self.cup_pick + 1, input),
                (Phase::Cup, Cmd::Back) => self.screen(Phase::Select),
                (Phase::Cup, Cmd::Confirm) if self.cup_pick < CUPS.len() => {
                    let run = Run::new(self.cup_pick);
                    let first = run.next_course().unwrap_or(0);
                    self.run = Some(run);
                    return self.switch(Phase::Race, first, input);
                }
                (Phase::Cup, Cmd::Confirm) => return self.switch(Phase::Course, self.single, input),
                (Phase::Standings, Cmd::Confirm) => match self.run.as_ref().and_then(Run::next_course) {
                    Some(next) => return self.switch(Phase::Race, next, input),
                    None => return self.cup_page(self.cup_pick, input),
                },
                (Phase::Standings, Cmd::Back) if guesting => return self.leave(None),
                (Phase::Standings, Cmd::Back) if hosting => return self.cup_page(self.cup_pick, input),
                (Phase::Standings, Cmd::Back) => return self.switch(Phase::Title, self.course, input),
                (Phase::Course, Cmd::Confirm) => return self.switch(Phase::Race, self.course, input),
                (Phase::Course, Cmd::Back) => return self.cup_page(CUPS.len(), input),
                (Phase::Course, Cmd::Left) => return self.switch(Phase::Course, (self.course + n - 1) % n, input),
                (Phase::Course, Cmd::Right) => return self.switch(Phase::Course, (self.course + 1) % n, input),
                (Phase::Course | Phase::Cup | Phase::Title, Cmd::Up) => self.level = (self.level + 1).min(DIFFICULTY.len() - 1),
                (Phase::Course | Phase::Cup | Phase::Title, Cmd::Down) => self.level = self.level.saturating_sub(1),
                (Phase::Select, Cmd::Back) if hosting || guesting => return self.leave(None),
                (Phase::Select, Cmd::Back) => self.screen(Phase::Title),
                (Phase::Select, Cmd::Left) => {
                    self.choose(ROSTER.len() - 1);
                }
                (Phase::Select, Cmd::Right) => {
                    self.choose(1);
                }
                (Phase::Race, Cmd::Pause) => self.paused = !self.paused,
                // a host keeps the others, back on the cup page
                (Phase::Race, Cmd::Back) if hosting && (self.paused || self.player_done()) => return self.cup_page(self.cup_pick, input),
                (Phase::Race, Cmd::Back) if self.paused => return self.switch(Phase::Title, self.course, input),
                // after the finish Esc is the title, as the results card says
                (Phase::Race, Cmd::Back) if self.player_done() => return self.switch(Phase::Title, self.course, input),
                (Phase::Race, Cmd::Back) => self.paused = true,
                // others are still on the course
                (Phase::Race, Cmd::Confirm | Cmd::Restart) if self.player_done() && self.waiting().is_some() => {}
                // a cup race counts once it is run
                (Phase::Race, Cmd::Restart) if self.run.is_some() && self.player_done() => {}
                (Phase::Race, Cmd::Restart) => return self.switch(Phase::Race, self.course, input),
                (Phase::Race, Cmd::Confirm) if self.paused => self.paused = false,
                (Phase::Race, Cmd::Confirm) if self.player_done() && self.run.is_some() => {
                    self.score_race();
                    return;
                }
                // after the finish Enter goes on to the course page with the
                // next course picked (Enter again races it); R races this
                // one again (David, 2026-11-23: it used to restart the same
                // course)
                (Phase::Race, Cmd::Confirm) if self.player_done() => return self.switch(Phase::Course, (self.course + 1) % n, input),
                _ => {}
            }
        }
        // a network race waits for nobody
        if (self.paused || self.help && self.phase == Phase::Race) && !self.hosting() {
            return;
        }
        let c = if self.phase == Phase::Race { input.controls(Instant::now()) } else { Controls::default() };
        if self.phase == Phase::Race && self.hosting() {
            let pick = self.pick;
            let inputs = match self.link.as_deref() {
                Some(Link::Host(h)) => h.inputs((pick, c)),
                _ => vec![(pick, c)],
            };
            self.step_with(&inputs);
            let snap = self.race.snapshot();
            if let Some(mut link) = self.link.take() {
                if let Link::Host(h) = link.as_mut() {
                    h.used_inputs();
                    h.send_frame(snap);
                    let lobby = self.lobby(h);
                    h.send_lobby(DT, lobby);
                }
                self.link = Some(link);
            }
        } else {
            self.step_race(c);
        }
    }

    /// From the story, or the title once it has been seen: on to the racers,
    /// or to the network page.
    fn after_story(&mut self) {
        self.story_seen = true;
        if self.together {
            self.browse(None);
        } else {
            self.screen(Phase::Select);
        }
    }

    /// Open a race for others to join, and go and choose a racer.
    pub fn host(&mut self) {
        self.link = Some(Box::new(Link::host(self.name.clone())));
        self.notice = None;
        self.screen(Phase::Select);
    }

    /// Dial a host; the page waits until it answers.
    pub fn join(&mut self, addr: iroh::EndpointAddr) {
        self.link = Some(Box::new(Link::join(addr, self.name.clone())));
        self.notice = None;
        self.screen(Phase::Net);
    }

    /// The network page, looking for races, with word of why we are back.
    pub fn browse(&mut self, notice: Option<String>) {
        self.link = Some(Box::new(Link::browse()));
        self.notice = notice;
        self.net_row = 0;
        self.run = None;
        self.screen(Phase::Net);
    }

    /// Out of a network game, back to the network page.
    fn leave(&mut self, why: Option<String>) {
        log::info!("left the network game: {why:?}");
        let (pick, course) = (self.pick, self.single);
        self.rebuild(Phase::Net, course, pick, &[pick], None);
        self.browse(why);
    }

    /// Racers other people have, over the network.
    fn taken(&self) -> Vec<usize> {
        match self.link.as_deref() {
            Some(Link::Host(h)) => h.seats.iter().map(|s| s.pick).collect(),
            Some(Link::Guest(g)) => g.lobby.iter().flat_map(|l| &l.players).filter(|p| Some(p.0) != g.seat).map(|p| p.2).collect(),
            _ => Vec::new(),
        }
    }

    /// The next racer `step` along that nobody else has.
    fn choose(&mut self, step: usize) {
        let taken = self.taken();
        for _ in 0..ROSTER.len() {
            self.pick = (self.pick + step) % ROSTER.len();
            if !taken.contains(&self.pick) {
                break;
            }
        }
        let pick = self.pick;
        match self.link.as_deref_mut() {
            Some(Link::Guest(g)) => g.send_pick(pick),
            Some(Link::Host(h)) => h.hurry(),
            _ => {}
        }
    }

    /// What to call a racer: whoever drives it over the network, or its own
    /// name.
    fn called(&self, who: usize) -> String {
        let name = match self.link.as_deref() {
            Some(Link::Host(h)) if who == self.pick => Some(&h.name),
            Some(Link::Host(h)) => h.seats.iter().find(|s| s.pick == who).map(|s| &s.name),
            Some(Link::Guest(g)) => g.lobby.iter().flat_map(|l| &l.players).find(|p| p.2 == who).map(|p| &p.1),
            _ => None,
        };
        name.map_or(ROSTER[who].name.to_string(), |n| n.chars().take(8).collect())
    }

    /// People the host should wait for before going on, and for how many
    /// seconds more at the most.
    fn waiting(&self) -> Option<(String, f32)> {
        if !self.hosting() {
            return None;
        }
        let left = PATIENCE - (self.race.time() - self.race.racers[self.pick].finished?);
        let still: Vec<String> = self.race.racers.iter().filter(|r| r.is_player() && r.finished.is_none()).map(|r| self.called(r.who)).collect();
        (left > 0.0 && !still.is_empty()).then(|| (still.join(", "), left))
    }

    /// The host's word on where everything stands.
    fn lobby(&self, h: &crate::netplay::Host) -> crate::proto::Lobby {
        let mut l = h.lobby(self.course, self.level, self.pick, self.phase == Phase::Race);
        l.run = self.run.clone();
        l.standings = self.phase == Phase::Standings;
        l.cup = (self.phase == Phase::Cup && self.cup_pick < CUPS.len()).then_some(self.cup_pick);
        l
    }

    /// Network work for this tick. True when it has handled the tick (a
    /// guest in a race only shows what the host sends).
    fn net_tick(&mut self, input: &mut Input) -> bool {
        // taken out for the duration; every way out puts it back or drops it
        let Some(mut link) = self.link.take() else { return false };
        match link.as_mut() {
            Link::Host(h) => {
                let racing = self.phase == Phase::Race;
                let before = h.seats.len();
                for who in h.poll(self.pick, racing, self.run.is_some()) {
                    if racing {
                        crate::netplay::hand_to_ai(&mut self.race, who, self.seed);
                    }
                }
                if h.seats.len() > before {
                    self.sounds.push((Sfx::Ding, 1.0));
                }
                if !racing {
                    let lobby = self.lobby(h);
                    h.send_lobby(DT, lobby);
                }
                self.link = Some(link);
                false
            }
            Link::Browse(b) => {
                b.refresh();
                self.net_row = self.net_row.min(b.found.len());
                self.link = Some(link);
                false
            }
            Link::Guest(g) => {
                g.keep_alive(DT);
                let heard = g.poll();
                if g.gone {
                    let why = g.status.clone();
                    self.leave(Some(why));
                    return true;
                }
                let my = g.my_pick();
                let mut frames = Vec::new();
                let mut lobby = None;
                for h in heard {
                    match h {
                        Heard::Lobby(l) => lobby = Some(l),
                        Heard::Frame(no, snap) => frames.push((no, snap)),
                    }
                }
                // a race we have not built yet: once the lobby that goes
                // with it is here, so the course and the drivers are right
                let start = match (frames.last(), &g.lobby) {
                    (Some(&(no, _)), Some(l)) if l.race_no == no && l.racing && (g.race_no != no || self.phase != Phase::Race) => Some((no, l.clone())),
                    _ => None,
                };
                if let Some((no, _)) = &start {
                    g.race_no = *no;
                }
                let race_no = g.race_no;
                self.link = Some(link);
                let Some(my) = my else { return false };
                if let Some((_, l)) = start {
                    let humans: Vec<usize> = l.players.iter().map(|p| p.2).collect();
                    let link = self.link.take();
                    self.level = l.level;
                    self.run = l.run;
                    self.rebuild(Phase::Race, l.course, my, &humans, link);
                    input.clear();
                } else if let Some(l) = lobby {
                    self.heard_lobby(l, my);
                }
                if self.phase != Phase::Race {
                    return false;
                }
                let c = input.controls(Instant::now());
                if let Some(Link::Guest(g)) = self.link.as_deref_mut() {
                    g.send_input(c);
                }
                for (_, snap) in frames.into_iter().filter(|f| f.0 == race_no) {
                    self.t += DT;
                    self.race.apply(*snap);
                    self.after_step();
                }
                // menus and the like still work while racing as a guest
                for c in std::mem::take(&mut input.cmds) {
                    match c {
                        Cmd::Exit => self.exit = true,
                        Cmd::Help => self.help = !self.help,
                        Cmd::Mute | Cmd::Music => self.audio_cmds.push(c),
                        Cmd::Back | Cmd::Confirm if self.help => self.help = false,
                        Cmd::Back if self.paused => {
                            self.leave(None);
                            return true;
                        }
                        Cmd::Back => self.paused = true,
                        Cmd::Confirm => self.paused = false,
                        _ => {}
                    }
                }
                true
            }
        }
    }

    /// A guest follows the host from screen to screen.
    fn heard_lobby(&mut self, l: crate::proto::Lobby, my: usize) {
        self.level = l.level;
        match self.phase {
            Phase::Net => {
                self.pick = my;
                self.screen(Phase::Select);
            }
            Phase::Race | Phase::Select if l.standings && l.run.is_some() => {
                self.pick = my;
                self.run = l.run;
                self.show_standings();
            }
            // the host is choosing again: back to the racers
            Phase::Race | Phase::Standings if !l.racing && !l.standings => {
                let link = self.link.take();
                self.run = None;
                self.rebuild(Phase::Select, l.course, my, &[my], link);
            }
            _ => {}
        }
    }

    fn player_done(&self) -> bool {
        self.race.racers[self.pick].finished.is_some() && self.race.racers[self.pick].is_player()
    }

    fn step_race(&mut self, c: Controls) {
        let inputs: Vec<(usize, Controls)> = if self.phase == Phase::Race { vec![(self.pick, c)] } else { Vec::new() };
        self.step_with(&inputs);
    }

    fn step_with(&mut self, inputs: &[(usize, Controls)]) {
        self.t += DT;
        let me = self.me();
        let before = self.race.racers[me].last;
        self.race.step_with(inputs);
        let after = self.race.racers[me].last;
        if self.phase == Phase::Race && after != before {
            log::debug!("controls {after:?}");
        }
        self.after_step();
    }

    /// Everything that follows a step of the race: camera, birds, sounds,
    /// particles, messages.
    fn after_step(&mut self) {
        let me = self.me();
        self.cam.follow(&self.race.racers[me].kart, &self.race.track, DT);
        let where_: Vec<(f32, f32)> = self.race.racers.iter().map(|r| (r.kart.x, r.kart.y)).collect();
        let ground = self.race.track.height(self.cam.x, self.cam.y);
        self.birds.step(DT, &where_, (self.cam.x, self.cam.y, self.cam.angle, ground));
        self.react(me);
        self.spawn_particles();
        for p in &mut self.particles {
            p.x += p.vx * DT;
            p.y += p.vy * DT;
            p.z += p.vz * DT;
            p.vz -= 30.0 * DT;
            if p.z < 0.0 {
                p.z = 0.0;
                p.vz = 0.0;
            }
            p.life -= DT * 1.8;
        }
        self.particles.retain(|p| p.life > 0.0);
        if let Some((_, t, _)) = &mut self.flash {
            *t -= DT;
            if *t <= 0.0 {
                self.flash = None;
            }
        }
    }

    /// How loud something at (x, y) is from where the camera is.
    fn near(&self, x: f32, y: f32) -> f32 {
        let d = (x - self.race.racers[self.me()].kart.x).hypot(y - self.race.racers[self.me()].kart.y);
        (1.0 - d / 150.0).clamp(0.0, 1.0)
    }

    /// Messages, effects and sounds for what just happened.
    fn react(&mut self, me: usize) {
        let playing = self.phase == Phase::Race;
        let events = self.race.racers[me].kart.events.clone();
        for e in &events {
            let sfx = match e {
                Event::Hop => Some((Sfx::Hop, 0.7)),
                Event::Tier(1) => Some((Sfx::Tier1, 1.0)),
                Event::Tier(2) => Some((Sfx::Tier2, 1.0)),
                Event::Tier(_) => Some((Sfx::Tier3, 1.0)),
                Event::Boost(_) | Event::GoodStart => Some((Sfx::Boost, 1.0)),
                Event::RocketStart => Some((Sfx::Fanfare, 1.0)),
                Event::Stall => Some((Sfx::Stall, 1.0)),
                Event::Bank => Some((Sfx::Thud, 0.8)),
                Event::Tree => Some((Sfx::Thunk, 1.0)),
                Event::Hit => Some((Sfx::Hit, 1.0)),
                Event::Launch => Some((Sfx::Launch, 0.9)),
                Event::Trick => Some((Sfx::Zing, 0.5)),
                Event::Land { trick: true } => Some((Sfx::Trick, 1.0)),
                Event::Land { trick: false } => Some((Sfx::Land, 1.0)),
                Event::Splash => Some((Sfx::Splash, 1.0)),
                Event::Crevasse => Some((Sfx::Thud, 1.0)),
            };
            if let Some(s) = sfx {
                self.sounds.push((s.0, if playing { s.1 } else { s.1 * 0.4 }));
            }
            if let Event::Land { trick: true } = e {
                self.sounds.push((Sfx::Land, 0.8));
            }
        }
        if playing {
            // the countdown beeps, then GO
            let count = if self.race.counting_down() { (COUNTDOWN - self.race.clock).ceil() as i32 } else { 0 };
            if count != self.last_count {
                self.sounds.push((if count == 0 { Sfx::Go } else { Sfx::Beep }, 1.0));
                self.last_count = count;
            }
            let p = &self.race.racers[me];
            if p.lap_times.len() != self.last_laps {
                self.last_laps = p.lap_times.len();
                if p.finished.is_none() {
                    self.sounds.push((Sfx::Lap, 1.0));
                    if p.lap == LAPS {
                        self.sounds.push((Sfx::Fanfare, 0.8));
                    }
                }
                self.keep_times(me);
            }
            let p = &self.race.racers[me];
            if p.roulette > 0.0 && ((p.roulette * 14.0).floor() != ((p.roulette + DT) * 14.0).floor()) {
                self.sounds.push((Sfx::Tick, 0.8));
            }
        }
        for e in events {
            if playing {
                log::info!("event {e:?}");
            }
            let (text, col): (&str, Rgb) = match e {
                Event::RocketStart => ("ROCKET START!", (255, 210, 80)),
                Event::GoodStart => ("GOOD START", (180, 230, 255)),
                Event::Stall => ("STALLED", (240, 90, 80)),
                Event::Splash => ("SPLASH!", (120, 190, 255)),
                Event::Crevasse => ("CREVASSE!", (150, 214, 244)),
                _ => continue,
            };
            self.flash = Some((text.into(), 1.2, col));
        }
        let notes = self.race.notes.clone();
        if playing {
            let r = &self.race.racers[me];
            let c = &mut self.coach;
            c.powder = if r.kart.surface == Surface::Powder { c.powder + DT } else { 0.0 };
            let still = r.kart.speed.abs() < 4.0 && r.kart.stun <= 0.0 && !self.race.counting_down();
            c.idle = if still { c.idle + DT } else { 0.0 };
            c.drifted |= r.kart.drift != 0;
            c.got_item |= r.item.is_some();
            c.used_item |= notes.iter().any(|n| matches!(n, Note::Used(i, _) if *i == me));
        }
        let quiet = if playing { 1.0 } else { 0.35 };
        for n in &notes {
            let pos = |i: usize| (self.race.racers[i].kart.x, self.race.racers[i].kart.y);
            let (sfx, at) = match *n {
                Note::Burst(x, y) => (Sfx::Pop, Some((x, y))),
                Note::Got(i, _) if i == me => (Sfx::Ding, None),
                Note::Used(i, item) => (
                    match item {
                        Item::Snowball => Sfx::Throw,
                        Item::Present => Sfx::Lob,
                        Item::Tinsel => Sfx::Zing,
                        Item::Peppermint | Item::Mistletoe => Sfx::Chime,
                    },
                    if i == me { None } else { Some(pos(i)) },
                ),
                Note::Kiss(_, b) => (Sfx::Smooch, if b == me { None } else { Some(pos(b)) }),
                Note::Hit(i, _) if i != me => (Sfx::Hit, Some(pos(i))),
                Note::SantaComing => (Sfx::Horn, None),
                Note::SantaMissed(i) if i == me => (Sfx::Trick, None),
                Note::SantaPresent(i) => (Sfx::Chime, if i == me { None } else { Some(pos(i)) }),
                Note::SantaCaught(i) => (Sfx::Whack, if i == me { None } else { Some(pos(i)) }),
                Note::Finished(i) if i == me => (Sfx::Finish, None),
                Note::Twister(i) => (Sfx::Launch, if i == me { None } else { Some(pos(i)) }),
                Note::Penguin(i) => (Sfx::Honk, if i == me { None } else { Some(pos(i)) }),
                Note::Swipe(i) => (Sfx::Roar, if i == me { None } else { Some(pos(i)) }),
                Note::Pounced(i) => (Sfx::Hit, if i == me { None } else { Some(pos(i)) }),
                Note::Stolen(i) => (Sfx::Giggle, if i == me { None } else { Some(pos(i)) }),
                Note::Thrown(x, y) => (Sfx::Lob, Some((x, y))),
                Note::Frost => match self.race.folklore.moroz {
                    Some(m) => (Sfx::Chime, Some((m.x, m.y))),
                    None => continue,
                },
                Note::Gift(i) => (Sfx::Ding, if i == me { None } else { Some(pos(i)) }),
                Note::Yowl => match self.race.folklore.cat {
                    Some(c) => (Sfx::Yowl, Some((c.x, c.y))),
                    None => continue,
                },
                _ => continue,
            };
            let v = at.map_or(1.0, |(x, y)| self.near(x, y) * 0.7);
            self.sounds.push((sfx, v * quiet));
        }
        for n in notes {
            match n {
                Note::Burst(x, y) => self.confetti(x, y),
                Note::Blizzard if playing => self.flash = Some(("BLIZZARD!".into(), 1.6, (220, 236, 255))),
                Note::Twister(i) if i == me && playing => self.flash = Some(("WHOOSH!".into(), 1.2, (220, 236, 255))),
                Note::Swipe(i) if i == me && playing => self.flash = Some(("SWIPED!".into(), 1.2, (240, 236, 222))),
                Note::Pounced(i) if i == me && playing => self.flash = Some(("YULE CAT!".into(), 1.2, (255, 220, 60))),
                Note::Stolen(i) if i == me && playing => self.flash = Some(("YULE LAD|STOLE YOUR ITEM!".into(), 1.6, (196, 170, 120))),
                Note::Gift(i) if i == me && playing => self.flash = Some(("A GIFT FROM|SNEGUROCHKA!".into(), 1.6, (190, 226, 255))),
                Note::SantaComing if playing => {
                    let text = if self.race.santa.visits <= 1 { "SANTA'S AWAKE!" } else { "SANTA'S BACK!" };
                    self.flash = Some((text.into(), 2.0, SANTA_COLOUR));
                }
                Note::SantaMissed(i) if i == me && playing => self.flash = Some(("HE MISSED YOU!".into(), 1.4, (120, 240, 170))),
                Note::SantaPresent(i) if i == me && playing => self.flash = Some(("SANTA STOPPED|FOR THE PRESENT!".into(), 1.8, (120, 240, 170))),
                // when he catches someone Santa says it himself, in a speech bubble as he rolls past
                Note::Kiss(a, b) if (a == me || b == me) && playing => self.flash = Some(("SMOOCH!".into(), 1.0, (255, 110, 160))),
                Note::Got(i, item) if i == me && playing => log::info!("got {item:?}"),
                _ => {}
            }
        }
    }

    fn confetti(&mut self, x: f32, y: f32) {
        const COLS: [Rgb; 5] = [(230, 50, 70), (250, 210, 70), (60, 200, 110), (90, 150, 255), (250, 250, 250)];
        for k in 0..24 {
            let (a, b, c) = (self.rand(), self.rand(), self.rand());
            let ang = a * std::f32::consts::TAU;
            self.particles.push(Particle { x, y, z: 1.5, vx: ang.cos() * (6.0 + b * 10.0), vy: ang.sin() * (6.0 + b * 10.0), vz: 8.0 + c * 12.0, life: 1.0 + c * 0.6, colour: COLS[k % 5] });
        }
    }

    fn spawn_particles(&mut self) {
        let (cx, cy) = (self.cam.x, self.cam.y);
        for i in 0..self.race.racers.len() {
            let k = self.race.racers[i].kart.clone();
            if (k.x - cx).hypot(k.y - cy) > 160.0 {
                continue;
            }
            if k.events.contains(&Event::Splash) {
                // a plume of water and broken ice where they went in
                for j in 0..30 {
                    let (a, b, c) = (self.rand(), self.rand(), self.rand());
                    let ang = a * std::f32::consts::TAU;
                    let col = if j % 3 == 0 { (250, 252, 255) } else { (110, 170, 230) };
                    self.particles.push(Particle { x: k.x, y: k.y, z: 0.5, vx: ang.cos() * (3.0 + b * 7.0), vy: ang.sin() * (3.0 + b * 7.0), vz: 10.0 + c * 14.0, life: 1.0 + c * 0.5, colour: col });
                }
                if i != self.me() {
                    let v = self.near(k.x, k.y) * 0.7;
                    self.sounds.push((Sfx::Splash, v));
                }
            }
            let (c, s) = (k.heading.cos(), k.heading.sin());
            let spray = k.speed.abs() > 12.0 && (k.drift != 0 || k.surface == Surface::Powder);
            let tier = k.tier();
            let emit = |g: &mut Game, side: f32, colour: Rgb, up: f32, n: usize| {
                for _ in 0..n {
                    let (r1, r2, r3) = (g.rand(), g.rand(), g.rand());
                    let bx = k.x - c * 1.8 + -s * side * 1.4;
                    let by = k.y - s * 1.8 + c * side * 1.4;
                    let out = side * (4.0 + r1 * 8.0);
                    g.particles.push(Particle {
                        x: bx,
                        y: by,
                        z: 0.2,
                        // mostly carried along with the racer, so it hangs at its sides
                        vx: -c * (2.0 + r2 * 4.0) + -s * out + k.travel.cos() * k.speed * 0.85,
                        vy: -s * (2.0 + r2 * 4.0) + c * out + k.travel.sin() * k.speed * 0.85,
                        vz: up * (0.6 + r3),
                        life: 0.5 + r3 * 0.4,
                        colour,
                    });
                }
            };
            if spray {
                emit(self, 1.0, (250, 252, 255), 9.0, 2);
                emit(self, -1.0, (250, 252, 255), 9.0, 2);
            }
            if tier > 0 {
                emit(self, -(k.drift as f32), render::tier_colour(tier, self.race.clock), 5.0, 1);
            }
            if k.boost > 0.0 {
                emit(self, 0.3, (255, 220, 120), 3.0, 1);
                emit(self, -0.3, (255, 240, 200), 3.0, 1);
            }
        }
        if self.particles.len() > 900 {
            let extra = self.particles.len() - 900;
            self.particles.drain(0..extra);
        }
    }

    fn scene_canvas(&self, cols: u16, rows: u16) -> Canvas {
        let mut cv = Canvas::new(cols, rows);
        let scene = Scene { race: &self.race, birds: &self.birds, cam: self.cam, particles: &self.particles, time: self.race.clock };
        render::draw_scene(&mut cv, &scene);
        cv
    }

    fn overlay(&self, cv: &mut Canvas) {
        let big = ((cv.w as i32) / 70).clamp(1, 4);
        match self.phase {
            Phase::Title => self.draw_title_canvas(cv, big),
            Phase::Story => {}
            Phase::Select => self.draw_select_canvas(cv, big),
            Phase::Course => self.draw_course_canvas(cv, big),
            Phase::Net => {
                dim(cv);
                big_text(cv, "RACE TOGETHER", cv.h as i32 / 8, big, (250, 210, 70));
            }
            Phase::Cup => self.draw_cup_canvas(cv, big),
            Phase::Standings => self.draw_standings_canvas(cv, big),
            Phase::Race => self.draw_race_canvas(cv, big),
        }
    }

    pub fn draw(&self, f: &mut Frame, input: &Input) {
        let area = f.area();
        let mut cv = if self.phase == Phase::Story {
            // the story has its own pictures, not the race
            let mut cv = Canvas::new(area.width, area.height);
            let clear = caption_boxes(cv.w, cv.h / 2);
            crate::story::draw_comic(&mut cv, self.t, &clear);
            cv
        } else {
            self.scene_canvas(area.width, area.height)
        };
        self.overlay(&mut cv);
        let buf = f.buffer_mut();
        cv.flush(buf, area);
        match self.phase {
            Phase::Title => self.draw_title_hud(buf, area, input),
            Phase::Story => self.draw_story(buf, area),
            Phase::Select => self.draw_select_hud(buf, area),
            Phase::Course => self.draw_course_hud(buf, area),
            Phase::Net => self.draw_net_hud(buf, area),
            Phase::Cup => self.draw_cup_hud(buf, area),
            Phase::Standings => self.draw_standings_hud(buf, area),
            Phase::Race => self.draw_race_hud(buf, area, input),
        }
        if self.help {
            draw_help(buf, area, input);
        }
    }

    fn draw_title_canvas(&self, cv: &mut Canvas, big: i32) {
        // the race carries on, dimmed, behind the title and the tagline in
        // the same pixel lettering
        dim(cv);
        let (w, h) = (cv.w as i32, cv.h as i32);
        let wide = |text: &str, scale: i32| text.split('|').map(|l| big_width(l, scale)).max().unwrap_or(0);
        let tall = |text: &str, scale: i32| if text.is_empty() { 0 } else { text.split('|').count() as i32 * 7 * scale };
        let mut title = big + 1;
        while title > 1 && wide(TITLE, title) + 2 > w {
            title -= 1;
        }
        // the most words, then the largest letters, that fit between the
        // title and the key hints
        let room = h - TITLE_HINTS * 2 - 2 - tall(TITLE, title);
        let gaps = |happy: &str| if happy.is_empty() { 3 } else { 5 };
        let (tag, happy, small) = TAGLINES
            .iter()
            .flat_map(|&(tag, happy)| (1..=(big - 1).max(1)).rev().map(move |s| (tag, happy, s)))
            .find(|&(tag, happy, s)| wide(tag, s).max(wide(happy, s)) + 4 <= w && tall(tag, s) + tall(happy, s) + gaps(happy) <= room)
            .unwrap_or(("", "", 1));
        // what is left over opens up the gaps and the space above
        let mut spare = (room - tall(tag, small) - tall(happy, small) - gaps(happy)).max(0);
        let mut take = |most: i32| {
            let n = most.clamp(0, spare);
            spare -= n;
            n
        };
        let after_title = 3 + take(h / 10 - 3);
        let after_tag = 2 + take(2);
        let mut y = 2 + take(h * 16 / 100 - 2);
        for (text, scale, colour, gap) in [(TITLE, title, (236, 60, 70), after_title), (tag, small, (214, 228, 255), after_tag), (happy, small, (250, 210, 70), 0)] {
            for line in text.split('|').filter(|l| !l.is_empty()) {
                big_text_at(cv, line, (w - big_width(line, scale)) / 2, y, scale, colour);
                y += 7 * scale;
            }
            y += gap;
        }
    }

    fn draw_select_canvas(&self, cv: &mut Canvas, big: i32) {
        dim(cv);
        big_text(cv, "CHOOSE YOUR RACER", (cv.h as i32) / 8, big, (250, 210, 70));
        stage(cv, self.pick, self.t, cv.w as f32 * 0.38, cv.h as f32 * 0.66);
    }

    fn draw_course_canvas(&self, cv: &mut Canvas, big: i32) {
        // the course itself shows behind, lightly shaded so text reads; the
        // bottom band is darker for the card
        let card = cv.h * 62 / 100;
        for (i, p) in cv.px.iter_mut().enumerate() {
            let k = if i / cv.w >= card { 0.6 } else { 0.2 };
            *p = render::mix(*p, (10, 12, 34), k);
        }
        big_text(cv, "CHOOSE YOUR COURSE", (cv.h as i32) / 9, big, (250, 210, 70));
        let name = courses()[self.course].0.to_uppercase();
        // clear of the lines under it in low windows
        let cy = (cv.h as i32 * 72 / 100).min(course_lines(cv.h as i32 / 2) * 2 - 4 * big - 1);
        big_text(cv, &name, cy, big, (240, 244, 255));
    }

    fn draw_course_hud(&self, buf: &mut Buffer, area: Rect) {
        let (w, h) = (area.width, area.height);
        let n = courses().len();
        let centre = |buf: &mut Buffer, y: u16, text: &str, style: Style| put_text(buf, w.saturating_sub(text.chars().count() as u16) / 2, y, text, style);
        let c = &crate::course::all()[self.course.min(courses().len() - 1)];
        let (look, what) = (c.look, c.about);
        let y = course_lines(h as i32).max(0) as u16;
        let belongs = cup::of_course(c.name).map_or(String::new(), |k| format!("{}: ", k.name));
        centre(buf, y, &format!(" {belongs}{look} "), panel_style());
        centre(buf, y + 1, &format!(" {what} "), panel_style());
        let name = courses()[self.course].0;
        let best = |kind: Kind| self.save.best(kind, name).map(|b| format!("{} {}", fmt_time(b.time), b.racer));
        let records = match (best(Kind::Lap), best(Kind::Race)) {
            (Some(lap), Some(race)) => format!(" Best lap {lap}    Best race {race} "),
            (Some(lap), None) => format!(" Best lap {lap} "),
            _ => " No times set here yet ".to_string(),
        };
        centre(buf, y + 2, &records, accent_style());
        // which course: a dot each, the chosen one lit
        let dots: String = (0..n).map(|k| if k == self.course { "● " } else { "○ " }).collect();
        centre(buf, y + 3, &format!("<  {}{} of {n}  >", dots, self.course + 1), accent_style());
        centre(buf, y + 4, &format!("Rivals:  {}  (Up/Down)", DIFFICULTY[self.level].0), panel_style());
        let keys = "Left/Right: course    Enter: race    Esc: back    F1: help";
        centre(buf, h.saturating_sub(1), keys, accent_style());
        // the course's shape, top right
        let (mw, mh) = ((w / 5).clamp(12, 34), (h / 4).clamp(5, 14));
        let marks = [(self.race.track.pts[0].0, self.race.track.pts[0].1, (255, 210, 80), '●')];
        render::minimap(buf, Rect::new(w.saturating_sub(mw + 2), (h as f32 * 0.22) as u16, mw, mh), &self.race.track.pts, &marks);
        self.draw_lobby(buf, area);
    }

    fn draw_cup_canvas(&self, cv: &mut Canvas, big: i32) {
        dim(cv);
        let cy = cv.h as i32 / 9;
        big_text(cv, "CHOOSE YOUR CUP", cy, big, (250, 210, 70));
        let name = CUPS.get(self.cup_pick).map_or("SINGLE RACE".to_string(), |c| c.name.to_uppercase());
        let y = cup_name_y(cv.h as i32, big);
        big_text(cv, &name, y, big, (240, 244, 255));
        if let Some(place) = self.trophy() {
            let half = big_width(&name, big) / 2;
            trophy(cv, cv.w as i32 / 2 - half - 9 * big, y - 4 * big, big, place);
        }
    }

    /// The best place in the cup on show against these rivals.
    fn trophy(&self) -> Option<u8> {
        self.save.cup_place(CUPS.get(self.cup_pick)?.name, DIFFICULTY[self.level].0)
    }

    fn draw_cup_hud(&self, buf: &mut Buffer, area: Rect) {
        let (w, h) = (area.width, area.height);
        let centre = |buf: &mut Buffer, y: u16, text: &str, style: Style| put_text(buf, w.saturating_sub(text.chars().count() as u16) / 2, y, text, style);
        let y = course_lines(h as i32).max(0) as u16;
        let single = [courses()[self.single].0];
        let (about, list): (&str, &[&str]) = CUPS.get(self.cup_pick).map_or(("Any course you like, one race.", &single), |c| (c.about, c.courses));
        self.draw_lobby(buf, area);
        // a map of each course, side by side
        let big = (w as i32 / 70).clamp(1, 4);
        let top = (cup_name_y(h as i32 * 2, big) / 2 + 2 * big + 1) as u16;
        let col = (w / list.len() as u16).min(44);
        let (room, mw) = (y.saturating_sub(top + 2), col.saturating_sub(3).min(36));
        let mh = room.min(mw / 2);
        let (x0, y0) = ((w - col * list.len() as u16) / 2, top + (room - mh) / 2);
        for (i, name) in list.iter().enumerate() {
            let x = x0 + col * i as u16;
            let pts = &crate::course::outlines()[cup::course_index(name)];
            render::minimap(buf, Rect::new(x + (col - mw) / 2, y0, mw, mh), pts, &[(pts[0].0, pts[0].1, (255, 210, 80), '●')]);
            let label = if list.len() > 1 { format!("{} {name}", i + 1) } else { name.to_string() };
            put_text(buf, x + col.saturating_sub(label.chars().count() as u16) / 2, y0 + mh, &label, panel_style());
        }
        centre(buf, y, &format!(" {about} "), panel_style());
        if self.cup_pick < CUPS.len() {
            let won = match self.trophy() {
                Some(1) => " You hold this cup! ".to_string(),
                Some(p) => format!(" Your best here: {} ", ordinal(p).to_lowercase()),
                None => format!(" {} races, points in each. Most points wins. ", list.len()),
            };
            centre(buf, y + 1, &won, accent_style());
        }
        let dots: String = (0..=CUPS.len()).map(|k| if k == self.cup_pick { "● " } else { "○ " }).collect();
        centre(buf, y + 3, &format!("<  {dots} >"), accent_style());
        centre(buf, y + 4, &format!("Rivals:  {}  (Up/Down)", DIFFICULTY[self.level].0), panel_style());
        let go = if self.cup_pick < CUPS.len() { "Enter: race" } else { "Enter: choose course" };
        centre(buf, h.saturating_sub(1), &format!("Left/Right: cup    {go}    Esc: back    F1: help"), accent_style());
    }

    fn draw_standings_canvas(&self, cv: &mut Canvas, big: i32) {
        dim(cv);
        let Some(run) = &self.run else { return };
        let cy = cv.h as i32 / 9;
        if !run.over() {
            big_text(cv, &run.cup().name.to_uppercase(), cy, big, (250, 210, 70));
            return;
        }
        let place = run.place_of(self.pick);
        let text = match place {
            1 => "YOU WIN THE CUP!".to_string(),
            2 => "SILVER!".to_string(),
            3 => "BRONZE!".to_string(),
            p => format!("{} OVERALL", ordinal(p)),
        };
        big_text(cv, &text, cy, big, medal(place));
        podium(cv, &run.standings(), self.t);
        if place <= 3 {
            let half = big_width(&text, big) / 2;
            trophy(cv, cv.w as i32 / 2 - half - 9 * big, cy - 4 * big, big, place);
            paper(cv, self.t);
        }
    }

    fn draw_standings_hud(&self, buf: &mut Buffer, area: Rect) {
        let Some(run) = &self.run else { return };
        let mut lines = vec![if run.over() { run.cup().name.to_string() } else { format!("After race {} of {}", run.done, run.cup().courses.len()) }, String::new()];
        for (p, i) in run.standings().into_iter().enumerate() {
            let mark = if i == self.pick { "  <" } else { "   " };
            lines.push(format!("{}  {:<9}{:>3}  +{:<2}{mark}", p + 1, self.called(i), run.points[i], run.gained[i]));
        }
        let (keys, x) = match run.next_course() {
            Some(next) => {
                lines.push(String::new());
                lines.push(format!("Next: {}", courses()[next].0));
                ("Enter: next race    Esc: leave the cup", None)
            }
            // beside the podium
            None => ("Enter: the cups    Esc: title", Some((area.width as f32 * 0.62) as u16)),
        };
        let keys = if self.guesting() {
            "The host goes on from here    Esc: leave"
        } else if self.hosting() && run.over() {
            "Enter: the cups"
        } else {
            keys
        };
        let refs: Vec<&str> = lines.iter().map(|s| s.as_str()).collect();
        let w = refs.iter().map(|l| l.chars().count()).max().unwrap_or(0) as u16 + 6;
        let at = match x {
            Some(x) => Rect::new(x.min(area.width.saturating_sub(w)), 0, w, area.height),
            None => area,
        };
        draw_box(buf, at, &refs);
        if run.over() {
            let says = match run.place_of(self.pick) {
                1 => "Santa: \"That's my cocoa mug. Give it back.\"",
                2 | 3 => "Santa: \"Very shiny. Now who's sweeping up the snow?\"",
                _ => "Santa: \"No cup? Good. The reindeer still need feeding.\"",
            };
            put_text(buf, area.width.saturating_sub(says.chars().count() as u16 + 2) / 2, area.height.saturating_sub(3), &format!(" {says} "), panel_style());
        }
        put_text(buf, area.width.saturating_sub(keys.len() as u16) / 2, area.height.saturating_sub(1), keys, accent_style());
    }

    /// A word of help for someone who has never finished a race: whatever
    /// matters most just now, or nothing.
    fn hint(&self, input: &Input) -> Option<&'static str> {
        if self.save.best.iter().any(|b| b.kind == Kind::Race) || self.paused || self.help {
            return None;
        }
        let r = &self.race;
        let p = &r.racers[self.me()];
        let pad = input.pad_name.is_some();
        let pick = |on_pad, exact, latched| if pad { on_pad } else if input.exact { exact } else { latched };
        if r.counting_down() {
            return Some(pick("Rocket start: press A just as the 1 appears", "Rocket start: hold Up just as the 1 appears", "Rocket start: press Up just as the 1 appears"));
        }
        let c = &self.coach;
        if p.finished.is_some() || r.time() < 0.8 {
            None
        } else if c.idle > 1.0 && !p.last.gas {
            Some(pick("Hold A to go", "Hold Up to go", "Press Up to go"))
        } else if c.powder > 0.7 {
            Some("Deep snow is slow: steer back onto the road")
        } else if r.santa.lit(self.me()).is_some() {
            Some("Swerve out of the headlights when they turn red: he can't brake")
        } else if r.santa.active && r.santa.visits <= 1 {
            Some("Santa is after whoever is in the lead")
        } else if p.item.is_some() && p.roulette <= 0.0 && !c.used_item {
            Some(pick("Press X to use your item", "Press X or E to use your item", "Press X or E to use your item"))
        } else if !c.drifted && (10.0..22.0).contains(&r.time()) {
            Some(pick("In a bend: hold the right shoulder to drift, let go to boost", "In a bend: hold Space to drift, let go to boost", "In a bend: Space to drift, Space again to boost"))
        } else if !c.got_item && (22.0..34.0).contains(&r.time()) {
            Some("Drive through the presents on the road for an item")
        } else {
            None
        }
    }

    fn draw_story(&self, buf: &mut Buffer, area: Rect) {
        // a yellow caption box in each panel as it lands
        let style = Style::default().fg(Color::Rgb(20, 16, 24)).bg(Color::Rgb(255, 222, 70)).add_modifier(Modifier::BOLD);
        for (k, (x0, y0, lines)) in caption_layout(area.width as usize, area.height as usize).into_iter().enumerate() {
            if self.t < crate::story::BEAT * k as f32 + 0.12 {
                continue;
            }
            for (i, l) in lines.iter().enumerate() {
                put_text(buf, x0, y0 + i as u16, &format!(" {l} "), style);
            }
        }
        if crate::story::comic_done(self.t) {
            let foot = " Enter: RACE! ";
            put_text(buf, area.width.saturating_sub(foot.len() as u16) / 2, area.height.saturating_sub(1), foot, accent_style());
        }
    }

    fn draw_select_hud(&self, buf: &mut Buffer, area: Rect) {
        let who = &ROSTER[self.pick];
        let c = who.colour();
        let x = (area.width as f32 * 0.58) as u16;
        let y = (area.height as f32 * 0.30) as u16;
        put_text(buf, x, y, &format!(" {} ", who.name), Style::default().fg(Color::Rgb(c.0, c.1, c.2)).bg(Color::Rgb(14, 18, 44)).add_modifier(Modifier::BOLD));
        put_text(buf, x, y + 1, &format!(" on {} ", who.ride_name), panel_style());
        // stats as bars, scaled across the roster
        let stat = |f: fn(&crate::kart::Stats) -> f32| {
            let v = f(&who.stats);
            let (lo, hi) = ROSTER.iter().map(|w| f(&w.stats)).fold((f32::MAX, f32::MIN), |(a, b), x| (a.min(x), b.max(x)));
            2 + ((v - lo) / (hi - lo).max(1e-3) * 8.0).round() as usize
        };
        let rows: [(&str, usize); 4] = [("SPEED   ", stat(|s| s.top)), ("ACCEL   ", stat(|s| s.accel)), ("HANDLING", stat(|s| s.turn + s.grip * 0.1)), ("WEIGHT  ", stat(|s| s.weight))];
        for (i, (label, n)) in rows.iter().enumerate() {
            let yy = y + 3 + i as u16;
            put_text(buf, x, yy, &format!(" {label} "), panel_style());
            for j in 0..10u16 {
                let on = (j as usize) < *n;
                put_text(buf, x + 11 + j, yy, "█", panel_style().fg(if on { Color::Rgb(c.0, c.1, c.2) } else { Color::Rgb(50, 56, 90) }));
            }
        }
        self.draw_lobby(buf, area);
        let keys = if self.guesting() { "Left/Right: choose    The host starts the race    Esc: leave" } else { "Left/Right: choose    Enter: go on    Esc: back    F1: help" };
        put_text(buf, area.width.saturating_sub(keys.len() as u16) / 2, area.height.saturating_sub(3), keys, accent_style());
        let pos = format!("{} of {}", self.pick + 1, ROSTER.len());
        put_text(buf, area.width.saturating_sub(pos.len() as u16) / 2, area.height.saturating_sub(4), &pos, panel_style());
    }

    fn draw_title_hud(&self, buf: &mut Buffer, area: Rect, input: &Input) {
        let y1 = area.height.saturating_sub(TITLE_HINTS as u16 - 1);
        let level = format!("Rivals:  {}  (Up/Down)", DIFFICULTY[self.level].0);
        put_text(buf, area.width.saturating_sub(level.len() as u16) / 2, y1.saturating_sub(1), &level, panel_style());
        let play = if self.together { " Play:  together, on the network  (Left/Right) " } else { " Play:  alone  (Left/Right) " };
        put_text(buf, area.width.saturating_sub(play.len() as u16) / 2, y1, play, accent_style());
        let keys = "Enter: go on    F1 or H: help    Esc: quit";
        put_text(buf, area.width.saturating_sub(keys.len() as u16) / 2, y1 + 1, keys, panel_style());
        if !input.exact {
            let l = "In this terminal: Up starts the gas, Down stops it, Space starts and ends a drift";
            let l = if l.len() > area.width as usize { "Up: gas on    Down: gas off    Space: drift on, off" } else { l };
            put_text(buf, area.width.saturating_sub(l.len() as u16) / 2, y1 + 2, l, panel_style());
        }
    }

    fn draw_race_canvas(&self, cv: &mut Canvas, big: i32) {
        let ch = cv.h as i32;
        let r = &self.race;
        let me = self.me();
        let p = &r.racers[me];
        if r.counting_down() {
            let n = (COUNTDOWN - r.clock).ceil() as i32;
            // below the item slot, however low the window
            big_text(cv, &n.to_string(), (ch * 2 / 5).max(item_box_px(cv.h) + 5 + 9 * big), big * 2, (255, 210, 80));
        } else if r.time() < 0.8 {
            big_text(cv, "GO!", ch * 2 / 5, big * 2, (90, 230, 120));
        } else if p.finished.is_some() {
            big_text(cv, "FINISH", (ch / 4).max(item_box_px(cv.h) + 4 + 4 * (big + 1)), big + 1, (255, 210, 80));
        } else if p.wrong_way > 0.8 && (r.clock * 3.0) as i32 % 2 == 0 {
            big_text(cv, "WRONG WAY", ch / 4, big, (240, 80, 70));
        } else if p.lap == LAPS && r.lap_time(me) < 2.0 && !p.lap_times.is_empty() {
            big_text(cv, "FINAL LAP", ch / 4, big, (255, 210, 80));
        }
        if let Some((text, _, col)) = &self.flash {
            if !r.counting_down() && r.time() >= 0.8 {
                // long messages sit high, just under the item slot, so
                // the scene stays in view
                let lines = text.split('|').count() as i32;
                let cy = if lines > 1 { item_box_px(cv.h) + 6 + lines * 7 * big / 2 } else { ch * 2 / 5 };
                big_text(cv, text, cy, big, *col);
            }
        }
        // item slot, top centre
        let box_px = item_box_px(cv.h);
        let (bx, by) = ((cv.w as i32 - box_px) / 2, 2);
        for y in by..by + box_px {
            for x in bx..bx + box_px {
                let edge = y == by || y == by + box_px - 1 || x == bx || x == bx + box_px - 1;
                cv.blend(x, y, if edge { (250, 210, 70) } else { (14, 18, 44) }, if edge { 1.0 } else { 0.8 });
            }
        }
        let shown = if p.roulette > 0.0 { Some(ITEMS[((r.clock * 14.0) as usize) % ITEMS.len()]) } else { p.item };
        if let Some(item) = shown {
            icon(cv, item, bx + box_px / 2, by + box_px / 2, ((box_px - 4) / 8).max(1));
        }
        // place, bottom right
        if !r.counting_down() {
            let text = ordinal(p.place);
            let col = match p.place {
                1 => (255, 210, 70),
                2 => (210, 220, 236),
                3 => (226, 150, 90),
                _ => (236, 240, 255),
            };
            let s = big + 1;
            big_text_at(cv, &text, cv.w as i32 - big_width(&text, s) - 3 * s, cv.h as i32 - 7 * s, s, col);
        }
    }

    fn draw_race_hud(&self, buf: &mut Buffer, area: Rect, input: &Input) {
        let r = &self.race;
        let me = self.me();
        let p = &r.racers[me];
        let k = &p.kart;
        put_text(buf, 1, 0, &format!(" LAP {}/{} ", p.lap.min(LAPS), LAPS), accent_style());
        put_text(buf, 1, 1, &format!(" {} ", fmt_time(p.finished.unwrap_or(r.time()))), panel_style());
        for (i, t) in p.lap_times.iter().enumerate() {
            let best = Some(*t) == r.best_lap(me);
            put_text(buf, 1, 2 + i as u16, &format!(" {} {} ", i + 1, fmt_time(*t)), if best { accent_style() } else { panel_style() });
        }
        if let Some(run) = &self.run {
            put_text(buf, 1, 5, &format!(" {} {}/{} ", run.cup().short, run.done + 1, run.cup().courses.len()), accent_style());
        }
        if let Some(h) = self.hint(input) {
            let h = format!(" {h} ");
            // in the countdown along the bottom, then under the item slot
            let y = if r.counting_down() { area.height.saturating_sub(1) } else { (item_box_px(area.height as usize * 2) / 2) as u16 + 3 };
            put_text(buf, area.width.saturating_sub(h.chars().count() as u16) / 2, y, &h, accent_style());
        }
        // standings, down the left
        let y0 = 6;
        if area.height > y0 + 8 {
            for place in 1..=r.racers.len() as u8 {
                let Some(i) = r.in_place(place) else { continue };
                let rc = &r.racers[i];
                let c = ROSTER[rc.who].colour();
                let st = if i == me { accent_style() } else { Style::default().fg(Color::Rgb(c.0, c.1, c.2)).bg(Color::Rgb(14, 18, 44)) };
                put_text(buf, 1, y0 + place as u16 - 1, &format!(" {place} {:<8}", self.called(rc.who)), st);
            }
        }
        if let (Some(item), true) = (p.item, p.roulette == 0.0) {
            let below = (item_box_px(area.height as usize * 2) / 2) as u16 + 1;
            let label = if p.ammo > 1 { format!(" {} x{} ", item.name(), p.ammo) } else { format!(" {} ", item.name()) };
            put_text(buf, area.width.saturating_sub(label.len() as u16) / 2, below + 1, &label, accent_style());
        }
        let kmh = (k.speed.abs() * 1.8) as i32;
        put_text(buf, 1, area.height.saturating_sub(1), &format!(" {kmh:3} km/h "), panel_style());
        if k.drift != 0 || k.boost > 0.0 {
            let filled = ((k.charge / crate::kart::TIERS[2]).min(1.0) * 9.0) as usize;
            let mut x = 13;
            put_text(buf, x, area.height.saturating_sub(1), if k.boost > 0.0 { " BOOST " } else { " DRIFT " }, accent_style());
            x += 7;
            for i in 0..9 {
                let on = i < filled && k.drift != 0;
                let col = match i / 3 {
                    0 => Color::Rgb(110, 200, 255),
                    1 => Color::Rgb(255, 200, 60),
                    _ => Color::Rgb(120, 240, 170),
                };
                put_text(buf, x + i as u16, area.height.saturating_sub(1), "█", panel_style().fg(if on { col } else { Color::Rgb(60, 66, 100) }));
            }
        }
        if r.santa.active {
            let d = (r.santa.kart.x - k.x).hypot(r.santa.kart.y - k.y) * 0.5;
            let who = r.santa.target.map_or("", |t| ROSTER[r.racers[t].who].name);
            let l = if who.is_empty() { format!(" SANTA {d:.0} m away ") } else { format!(" SANTA {d:.0} m away, after {who} ") };
            put_text(buf, area.width.saturating_sub(l.len() as u16) / 2, area.height.saturating_sub(1), &l, Style::default().fg(Color::Rgb(255, 230, 230)).bg(Color::Rgb(150, 20, 30)).add_modifier(Modifier::BOLD));
        }
        let mw = (area.width / 6).clamp(10, 28);
        let mh = (mw / 2).max(5);
        if area.width > mw + 30 && area.height > mh + 8 {
            let mut marks: Vec<(f32, f32, Rgb, char)> = vec![(k.x, k.y, (255, 255, 255), '●')];
            if r.santa.active {
                marks.push((r.santa.kart.x, r.santa.kart.y, SANTA_COLOUR, 'S'));
            }
            for (i, rc) in r.racers.iter().enumerate() {
                if i != me {
                    marks.push((rc.kart.x, rc.kart.y, ROSTER[rc.who].colour(), '•'));
                }
            }
            render::minimap(buf, Rect::new(area.width - mw - 1, 0, mw, mh), &r.track.pts, &marks);
            put_text(buf, area.width - mw - 1, mh, &format!("{:^w$}", r.track.name, w = mw as usize), panel_style());
        }
        if self.paused && self.link.is_some() {
            let leave = if self.guesting() { "Esc      leave the race" } else { "Esc      end the race for everyone" };
            let again = if self.guesting() { "" } else { "R        start it again" };
            draw_box(buf, area, &["THE RACE GOES ON", "", "Enter    back to it", leave, again]);
        } else if self.paused {
            draw_box(buf, area, &["PAUSED", "", "Enter/P  resume", "R        restart", if self.run.is_some() { "Esc      leave the cup" } else { "Esc      quit to title" }, "F1 or H  help"]);
        }
        if let Some(total) = p.finished {
            if r.time() - total > 1.5 {
                let mut lines = vec![format!("FINISHED {}", ordinal(p.place)), String::new()];
                for place in 1..=r.racers.len() as u8 {
                    let Some(i) = r.in_place(place) else { continue };
                    let rc = &r.racers[i];
                    let time = rc.finished.map_or("racing...".to_string(), fmt_time);
                    let mark = if i == me { "  <" } else { "" };
                    let points = if self.run.is_some() { format!("  +{:<2}", cup::points_for(place)) } else { String::new() };
                    lines.push(format!("{place}  {:<9}{time:<9}{points}{mark}", self.called(rc.who)));
                }
                lines.push(String::new());
                for (i, t) in p.lap_times.iter().enumerate() {
                    let mark = match Some(*t) == r.best_lap(me) {
                        true if self.new_best.0 => "  NEW RECORD!",
                        true => "  best",
                        false => "",
                    };
                    lines.push(format!("Lap {}   {}{mark}", i + 1, fmt_time(*t)));
                }
                if self.new_best.1 {
                    lines.push(format!("Race    {}  NEW RECORD!", fmt_time(total)));
                } else if let Some(b) = self.save.best(Kind::Race, r.track.name).filter(|b| b.time < total) {
                    lines.push(format!("Record  {} by {}", fmt_time(b.time), b.racer));
                }
                lines.push(String::new());
                let times = |n: u8| match n {
                    1 => "once".to_string(),
                    2 => "twice".to_string(),
                    n => format!("{n} times"),
                };
                lines.push(match (p.caught, p.dodged) {
                    (0, 0) => "Santa never caught you.".to_string(),
                    (0, d) => format!("Santa never caught you: you dodged him {}!", times(d)),
                    (c, 0) => format!("Santa caught you {}.", times(c)),
                    (c, d) => format!("Santa caught you {}; you dodged him {}.", times(c), times(d)),
                });
                lines.push(santa_says(p.place, p.caught).to_string());
                lines.push(String::new());
                lines.push(if let Some((who, secs)) = self.waiting() {
                    format!("Waiting for {who} (at most {secs:.0} s)")
                } else if self.guesting() {
                    "The host goes on from here    Esc: leave".into()
                } else if self.hosting() {
                    if self.run.is_some() { "Enter: cup standings    Esc: leave the cup" } else { "Enter: next course    R: race again    Esc: the cups" }.into()
                } else if self.run.is_some() { "Enter: cup standings    Esc: leave the cup".into() } else { "Enter: next course    R: race again    Esc: title".into() });
                let refs: Vec<&str> = lines.iter().map(|s| s.as_str()).collect();
                draw_box(buf, area, &refs);
            }
        }
        if !input.exact && r.counting_down() {
            put_text(buf, 1, area.height.saturating_sub(2), " gas latches: Up on, Down off; Space toggles drift ", panel_style());
        }
    }

    /// The rides to hear (the player's, the nearest rivals, Santa), the
    /// music, and whether Santa is after the player.
    pub fn soundscape(&self) -> (Vec<audio::Ride>, Music, bool) {
        let r = &self.race;
        let me = self.me();
        let (mx, my) = (r.racers[me].kart.x, r.racers[me].kart.y);
        let voice = |ride: crate::model::Ride| match ride {
            crate::model::Ride::Sleigh => audio::Voice::Sleigh,
            crate::model::Ride::Reindeer => audio::Voice::Hooves,
            crate::model::Ride::Snowmobile => audio::Voice::Motor,
            crate::model::Ride::Toboggan => audio::Voice::Runners,
            crate::model::Ride::Skis => audio::Voice::Skis,
            crate::model::Ride::Goat => audio::Voice::Hooves,
            crate::model::Ride::Broom => audio::Voice::Runners,
            crate::model::Ride::Plough => audio::Voice::Diesel,
        };
        let heard = |k: &crate::kart::Kart, ride, gain: f32| audio::Ride { voice: voice(ride), speed: if k.air { k.speed * 0.2 } else { k.speed }, gain };
        let mut rides = vec![heard(&r.racers[me].kart, ROSTER[r.racers[me].who].ride, if self.phase == Phase::Race { 1.0 } else { 0.3 })];
        let mut others: Vec<(f32, usize)> = (0..r.racers.len()).filter(|&i| i != me).map(|i| ((r.racers[i].kart.x - mx).hypot(r.racers[i].kart.y - my), i)).collect();
        others.sort_by(|a, b| a.0.total_cmp(&b.0));
        for &(d, i) in others.iter().take(3) {
            let g = (1.0 - d / 120.0).max(0.0).powi(2) * 0.6;
            rides.push(heard(&r.racers[i].kart, ROSTER[r.racers[i].who].ride, g));
        }
        if r.santa.active {
            let d = (r.santa.kart.x - mx).hypot(r.santa.kart.y - my);
            rides.push(heard(&r.santa.kart, crate::model::Ride::Plough, (1.0 - d / 260.0).max(0.0).powi(2)));
        }
        let music = match self.phase {
            Phase::Race if self.player_done() => Music::Menu,
            Phase::Race if r.counting_down() => Music::Off,
            Phase::Race if r.racers[me].lap == LAPS => Music::FinalLap,
            Phase::Race => Music::Race,
            _ => Music::Menu,
        };
        let chased = self.phase == Phase::Race && r.santa.active && r.santa.target == Some(me);
        (rides, music, chased)
    }

    /// How loud the wind is: the blizzard, and any snow tornado close by.
    pub fn wind(&self) -> f32 {
        let k = &self.race.racers[self.me()].kart;
        let near = self.race.weather.twisters.iter().map(|t| (1.0 - (t.x - k.x).hypot(t.y - k.y) / 60.0).max(0.0)).fold(0.0, f32::max);
        let gain = if self.phase == Phase::Race { 1.0 } else { 0.3 };
        (self.race.weather.blizzard * 0.8 + near * 0.6).min(1.0) * gain
    }

    /// The network page: host, or join one of the races found.
    fn draw_net_hud(&self, buf: &mut Buffer, area: Rect) {
        let (w, h) = (area.width, area.height);
        let centre = |buf: &mut Buffer, y: u16, text: &str, style: Style| put_text(buf, w.saturating_sub(text.chars().count() as u16) / 2, y, text, style);
        let bad = Style::default().fg(Color::Rgb(255, 230, 230)).bg(Color::Rgb(150, 20, 30)).add_modifier(Modifier::BOLD);
        let y = h * 3 / 10;
        let mut keys = "Up/Down: choose    Enter: go    Esc: back";
        match self.link.as_deref() {
            Some(Link::Guest(g)) => {
                centre(buf, y + 2, &format!(" {} ", g.status), accent_style());
                keys = "Esc: back";
            }
            Some(Link::Browse(b)) => {
                let mut rows = vec!["Host a race for the others to join".to_string()];
                rows.extend(b.found.iter().map(|f| {
                    let n = f.beacon.players;
                    format!("Join {}: {n} racer{}{}", f.beacon.name, if n == 1 { "" } else { "s" }, if f.beacon.in_game { ", racing now" } else { "" })
                }));
                let wide = rows.iter().map(|r| r.chars().count()).max().unwrap_or(0);
                for (i, r) in rows.iter().enumerate() {
                    let on = i == self.net_row;
                    centre(buf, y + 2 + i as u16 + (i > 0) as u16, &format!(" {} {r:<wide$} ", if on { ">" } else { " " }), if on { accent_style() } else { panel_style() });
                }
                if b.found.is_empty() {
                    centre(buf, y + 4, &format!(" {} ", b.status), panel_style());
                }
            }
            _ => {}
        }
        if let Some(n) = &self.notice {
            centre(buf, y, &format!(" {n} "), bad);
        }
        centre(buf, h.saturating_sub(5), " Up to eight on the same network. One hosts, the others join. ", panel_style());
        centre(buf, h.saturating_sub(4), &format!(" You are {}  (--name changes it) ", self.name), panel_style());
        centre(buf, h.saturating_sub(2), keys, accent_style());
    }

    /// On the menus of a network game: who is in along the top, and on the
    /// racer page what the host is up to, or how to join from afar.
    fn draw_lobby(&self, buf: &mut Buffer, area: Rect) {
        let centre = |buf: &mut Buffer, y: u16, text: &str| put_text(buf, area.width.saturating_sub(text.chars().count() as u16) / 2, y, text, accent_style());
        let list = |players: Vec<(&str, usize)>| players.iter().map(|(n, p)| format!("{n} ({})", ROSTER[*p].name)).collect::<Vec<_>>().join(", ");
        let last = area.height.saturating_sub(1);
        match self.link.as_deref() {
            Some(Link::Host(h)) => {
                let mut players = vec![(h.name.as_str(), self.pick)];
                players.extend(h.seats.iter().map(|s| (s.name.as_str(), s.pick)));
                let line = if h.id.is_none() { format!(" Hosting: {} ", h.status) } else if h.seats.is_empty() { " Hosting: waiting for others to join ".into() } else { format!(" Together: {} ", list(players)) };
                centre(buf, 0, &line);
                if let (Phase::Select, Some(id)) = (self.phase, &h.id) {
                    let far = format!(" From another network: --join {id} ");
                    centre(buf, last, &if far.len() > area.width as usize { format!(" --join {id} ") } else { far });
                }
            }
            Some(Link::Guest(g)) => {
                let Some(l) = &g.lobby else { return };
                centre(buf, 0, &format!(" Together: {} ", list(l.players.iter().map(|p| (p.1.as_str(), p.2)).collect())));
                let what = l.cup.map_or(courses()[l.course].0, |c| CUPS[c].name);
                centre(buf, last, &format!(" The host is looking at {what}, rivals {} ", DIFFICULTY[l.level].0));
            }
            _ => {}
        }
    }

    pub fn snapshot(&self) {
        let r = &self.race;
        let me = self.me();
        let p = &r.racers[me];
        let k = &p.kart;
        let order: Vec<&str> = (1..=r.racers.len() as u8).filter_map(|pl| r.in_place(pl)).map(|i| ROSTER[r.racers[i].who].name).collect();
        log::debug!(
            "snapshot phase {:?} course {} paused {} clock {:.2} lap {} place {} idx {}/{} pos ({:.1},{:.1}) heading {:.2} speed {:.1} surface {} drift {} charge {:.2} boost {:.2} stun {:.2} item {:?}x{} santa {} order {:?} controls {:?}",
            self.phase,
            r.track.name,
            self.paused,
            r.clock,
            p.lap,
            p.place,
            p.idx,
            r.track.len(),
            k.x,
            k.y,
            k.heading,
            k.speed,
            render::surface_name(k.surface),
            k.drift,
            k.charge,
            k.boost,
            k.stun,
            p.item,
            p.ammo,
            if r.santa.active { format!("after {:?}", r.santa.target) } else { "away".into() },
            order,
            p.last
        );
    }

    /// The scene with its pixel overlays (no HUD text), for a screenshot.
    pub fn shot(&self, cols: u16, rows: u16) -> Canvas {
        let mut cv = if self.phase == Phase::Story {
            let mut cv = Canvas::new(cols, rows);
            let clear = caption_boxes(cv.w, cv.h / 2);
            crate::story::draw_comic(&mut cv, self.t, &clear);
            cv
        } else {
            self.scene_canvas(cols, rows)
        };
        // SLEIGHRIDE_SCENE_ONLY=1: the world alone, no banners
        if std::env::var("SLEIGHRIDE_SCENE_ONLY").is_err() {
            self.overlay(&mut cv);
        }
        cv
    }

    /// Show the intro comic `t` seconds in, for screenshots.
    pub fn show_story(&mut self, t: f32) {
        self.phase = Phase::Story;
        self.t = t;
    }

    /// Advance on autopilot, for screenshots and tests.
    pub fn run_auto(&mut self, seconds: f32) {
        self.race.autopilot = true;
        for _ in 0..(seconds / DT) as usize {
            self.step_race(Controls::default());
        }
    }
}

/// Santa's verdict on the results card.
fn santa_says(place: u8, caught: u8) -> &'static str {
    match (place, caught) {
        (1, 0) => "Santa: \"...Fine. FINE. You're still polishing the runners.\"",
        (1, _) => "Santa: \"First place AND the naughty list. Impressive.\"",
        (_, 2..) => "Santa: \"Coal. All of you. Coal.\"",
        (p, _) if p as usize == ROSTER.len() => "Santa: \"Last? With MY reindeer? Back to the stables.\"",
        _ => "Santa: \"Back in the workshop by breakfast, the lot of you.\"",
    }
}

/// The first row of the lines under a course's name: six rows end at the
/// bottom of the window.
fn course_lines(rows: i32) -> i32 {
    (rows * 4 / 5).min(rows - 6)
}

/// The middle of the cup's name on the cup page, in pixels: under the
/// heading.
fn cup_name_y(h: i32, big: i32) -> i32 {
    h / 9 + 9 * big + 2
}

/// The colour of a place in a cup.
fn medal(place: u8) -> Rgb {
    match place {
        1 => (255, 210, 70),
        2 => (210, 220, 236),
        3 => (226, 150, 90),
        _ => (120, 130, 170),
    }
}

/// A little trophy in the medal's colour, seven pixels by eight.
fn trophy(cv: &mut Canvas, x0: i32, y0: i32, s: i32, place: u8) {
    let art = ["#######", "#.OOO.#", "#.OOO.#", ".#OOO#.", "..OOO..", "...O...", "..OOO..", ".OOOOO."];
    let c = medal(place);
    for (y, row) in art.iter().enumerate() {
        for (x, ch) in row.bytes().enumerate() {
            let col = match ch {
                b'#' => render::mix(c, (0, 0, 0), 0.25),
                b'O' if x < 3 => render::mix(c, (255, 255, 255), 0.4),
                b'O' => c,
                _ => continue,
            };
            for py in 0..s {
                for px in 0..s {
                    cv.put(x0 + x as i32 * s + px, y0 + y as i32 * s + py, col);
                }
            }
        }
    }
}

/// The cup's first three on snow blocks, turning slowly.
fn podium(cv: &mut Canvas, order: &[usize], t: f32) {
    let (w, h) = (cv.w as f32, cv.h as f32);
    let s = (w * 0.6 / 82.0).min(h / 62.0).max(0.4);
    let (half, foot) = (13.0 * s, h * 0.84);
    // second and third first, so the winner stands in front
    for (place, side, tall) in [(2u8, -1.0, 9.0), (3, 1.0, 5.0), (1, 0.0, 14.0)] {
        let Some(&who) = order.get(place as usize - 1) else { continue };
        let x = w * 0.31 + side * half * 2.0;
        let top = foot - tall * s;
        for y in top as i32..foot as i32 {
            for px in (x - half) as i32..(x + half) as i32 {
                let c = if (y as f32) < top + 2.0 { (246, 250, 255) } else { render::mix((206, 216, 240), (150, 164, 206), (y as f32 - top) / (tall * s)) };
                cv.put(px, y, c);
            }
        }
        let n = place.to_string();
        let ns = (s.round() as i32).max(1);
        if tall * s >= (8 * ns + 2) as f32 {
            big_text_at(cv, &n, x as i32 - big_width(&n, ns) / 2, top as i32 + 2 + ns, ns, medal(place));
        }
        let (frame, rise) = render::frame_of(ROSTER[who].ride, t * 18.0 + place as f32 * 5.0);
        let pose = Pose { sx: x, sy: top + s - rise * s, px: s * 0.85, yaw: t * 0.9 + place as f32, pitch: 0.28, roll: 0.0, nose: 0.0, fog: 0.0, haze: (0, 0, 0) };
        showcase()[who][frame].draw(cv, &pose);
    }
}

/// Coloured paper drifting down over the podium.
fn paper(cv: &mut Canvas, t: f32) {
    const COLS: [Rgb; 5] = [(230, 50, 70), (250, 210, 70), (60, 200, 110), (90, 150, 255), (250, 250, 250)];
    let (w, h) = (cv.w as f32, cv.h as f32);
    for k in 0..cv.w / 2 {
        let r = |m: f32| (k as f32 * m).sin().abs() * 97.0 % 1.0;
        let y = (r(12.9) + t * (0.12 + 0.1 * r(7.7))) % 1.0 * h;
        let x = r(3.1) * w + (t * 2.0 + k as f32).sin() * 2.0;
        // each scrap starts from above, so they come down like a curtain
        if y < t * h * 0.4 {
            cv.put(x as i32, y as i32, COLS[k % 5]);
        }
    }
}

fn item_box_px(canvas_h: usize) -> i32 {
    ((canvas_h as f32) * 0.13).clamp(10.0, 40.0) as i32
}

/// Showcase models for the menus: every animation frame of each racer.
fn showcase() -> &'static Vec<[Model; FRAMES]> {
    static M: OnceLock<Vec<[Model; FRAMES]>> = OnceLock::new();
    M.get_or_init(|| ROSTER.iter().map(|w| Model::frames(w.ride, &w.elf)).collect())
}

/// Darken the race behind a menu.
fn dim(cv: &mut Canvas) {
    for p in cv.px.iter_mut() {
        *p = render::mix(*p, (10, 12, 34), 0.55);
    }
}

/// A racer turning slowly on a lit snow stage centred on (sx, sy), going
/// through its animation as if moving at a canter.
fn stage(cv: &mut Canvas, who: usize, t: f32, sx: f32, sy: f32) {
    let s = (cv.h as f32 / 75.0).max(0.7);
    let (rx, ry) = (s * 26.0, s * 6.0);
    for y in (sy - ry * 6.0) as i32..(sy + ry * 1.6) as i32 {
        for x in (sx - rx * 1.4) as i32..(sx + rx * 1.4) as i32 {
            let (dx, dy) = ((x as f32 - sx) / rx, (y as f32 - sy) / ry);
            let floor = dx * dx + dy * dy;
            if floor <= 1.0 {
                // the stage: packed snow, brighter toward the middle
                cv.put(x, y, render::mix((236, 242, 255), (150, 164, 206), floor));
            } else if dy < 0.0 && dx.abs() < 1.0 + dy * -0.04 {
                // a soft beam of light from above
                cv.blend(x, y, (255, 246, 214), 0.10 * (1.0 - dx.abs()));
            }
        }
    }
    let (frame, rise) = render::frame_of(ROSTER[who].ride, t * 30.0);
    let pose = Pose { sx, sy: sy - rise * s, px: s, yaw: t * 0.9, pitch: 0.28, roll: 0.0, nose: 0.0, fog: 0.0, haze: (0, 0, 0) };
    showcase()[who][frame].draw(cv, &pose);
}

/// 8 x 8 item icons.
fn icon(cv: &mut Canvas, item: Item, cx: i32, cy: i32, s: i32) {
    let art: [&str; 8] = match item {
        Item::Snowball => ["..WWWW..", ".WWWWWW.", "WWWWWWBW", "WWWWWWBW", "WWWWWBBW", "WWWWBBBW", ".WBBBBB.", "..BBBB.."],
        Item::Present => ["..Y..Y..", "...YY...", "RRRYYRRR", "RRRYYRRR", "YYYYYYYY", "RRRYYRRR", "RRRYYRRR", "RRRYYRRR"],
        Item::Tinsel => ["Y......Y", ".Y....R.", "..Y..R..", "...YR...", "...RY...", "..R..Y..", ".R....Y.", "R......Y"],
        Item::Peppermint => ["..WWWW..", ".WRRWRW.", "WRWWRWRW", "WRWRRWRW", "WRWWWWRW", "WWRRRRWW", ".WWWWWW.", "..WWWW.."],
        Item::Mistletoe => ["...RR...", "..R..R..", "...GG...", "GG.GG.GG", ".GGGGGG.", "..GWWG..", "...WW...", "...W...."],
    };
    let (x0, y0) = (cx - 4 * s, cy - 4 * s);
    for (ry, row) in art.iter().enumerate() {
        for (rx, ch) in row.bytes().enumerate() {
            let c: Rgb = match ch {
                b'W' => (250, 250, 255),
                b'B' => (170, 196, 236),
                b'R' => (222, 40, 56),
                b'Y' => (250, 206, 60),
                b'G' => (50, 160, 70),
                _ => continue,
            };
            for py in 0..s {
                for px in 0..s {
                    cv.put(x0 + rx as i32 * s + px, y0 + ry as i32 * s + py, c);
                }
            }
        }
    }
}

/// A box of text in the middle of the screen, its first line the heading.
/// Where it is too tall for the window, the blank lines go.
fn draw_box(buf: &mut Buffer, area: Rect, lines: &[&str]) {
    let tight: Vec<&str> = lines.iter().copied().filter(|l| !l.is_empty()).collect();
    let lines = if lines.len() + 2 > area.height as usize { &tight[..] } else { lines };
    let w = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0) as u16 + 6;
    let h = lines.len() as u16 + 2;
    let x0 = area.x + area.width.saturating_sub(w) / 2;
    let y0 = area.y + area.height.saturating_sub(h) / 2;
    for y in 0..h {
        put_text(buf, x0, y0 + y, &" ".repeat(w as usize), panel_style());
    }
    for (i, l) in lines.iter().enumerate() {
        let st = if i == 0 { accent_style() } else { panel_style() };
        put_text(buf, x0 + 3, y0 + 1 + i as u16, l, st);
    }
}

fn draw_help(buf: &mut Buffer, area: Rect, input: &Input) {
    let mut lines = vec![
        "HELP",
        "",
        "Left/Right or A/D   steer",
        "Up or W             gas",
        "Down or S           brake, reverse",
        "Space or Shift      hold to hop and drift",
        "X, E or Ctrl        use your item (brake + item: drop a present behind)",
        "",
        "Drift: hold drift while steering. Sparks go blue, gold, then aurora;",
        "let go for a boost. Steer into the turn to charge faster.",
        "Deep powder slows you and stops sparks. Ice: hardly any grip.",
        "",
        "Items from the present boxes: snowballs (three), a present to lob,",
        "tinsel that chases the racer ahead, a peppermint boost, and",
        "mistletoe: hold it out and whoever comes close gets kissed.",
        "",
        "From lap 2 Santa comes after the leader in his snowplough. When his",
        "headlights turn red, swerve out of them (in a bend, to the outside):",
        "he can't brake.",
        "Or drop a present behind you: he always stops for a present.",
        "Holes in the ice: steer round. Crevasses: hit the ramp fast and fly.",
        "Conveyor belts carry you faster. Watch for shadows: presents incoming.",
        "",
        "Start: hit the gas as the 1 appears for a rocket start.",
        "",
        "Pad: stick or d-pad steer, A gas, B brake, R drift, X/Y/L item",
        "P pause   R restart   Esc back   F8 sound   M music   F1/H close",
    ];
    if !input.exact {
        lines.insert(7, "(this terminal: Up latches gas on, Down off, Space toggles drift)");
    }
    draw_box(buf, area, &lines);
}

#[cfg(test)]
mod tests {
    #[test]
    fn comic_captions_stay_clear_of_the_sound_words() {
        let mut bad = Vec::new();
        for (cols, rows) in [(80, 24), (100, 30), (100, 32), (120, 36), (160, 48), (200, 50), (240, 60), (300, 70)] {
            let boxes = super::caption_boxes(cols, rows);
            let words = crate::story::sound_words(cols, rows * 2, &boxes);
            for (k, &(bx0, bx1, by0, by1)) in boxes.iter().enumerate() {
                assert!(bx1 <= cols as f32, "{cols}x{rows}: caption {k} runs off the page");
                for &(word, cx, cy, r, scale) in &words {
                    let half = crate::render::big_width(word, scale) as f32 / 2.0;
                    assert!(cx - half >= 0.0 && cx + half <= cols as f32, "{cols}x{rows}: {word} runs off the page");
                    let (nx, ny) = (cx.clamp(bx0, bx1), cy.clamp(by0, by1));
                    let d = ((nx - cx) / r).hypot((ny - cy) * 1.3 / r);
                    if d <= 1.0 || cy > (rows * 2) as f32 {
                        bad.push(format!("{cols}x{rows}: caption {k} under {word} ({bx0}..{bx1}, {by0}..{by1} vs {cx:.0},{cy:.0} r {r:.0})"));
                    }
                }
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }

    use super::*;
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;

    fn screen_text(g: &Game, input: &Input) -> String {
        screen_text_at(g, input, 140, 44)
    }

    fn screen_text_at(g: &Game, input: &Input, cols: u16, rows: u16) -> String {
        let mut term = Terminal::new(TestBackend::new(cols, rows)).unwrap();
        term.draw(|f| g.draw(f, input)).unwrap();
        let buf = term.backend().buffer().clone();
        buf.content().iter().map(|c| c.symbol().to_string()).collect::<Vec<_>>().chunks(cols as usize).map(|r| r.concat()).collect::<Vec<_>>().join("\n")
    }

    #[test]
    fn the_bottom_bar_says_how_close_santa_is() {
        let input = Input::new(false);
        let mut g = Game::new(Phase::Race, 0, 0, 1);
        g.run_auto(5.0);
        g.race.santa.active = true;
        g.race.santa.target = Some(g.me());
        assert!(screen_text_at(&g, &input, 80, 24).contains("m away, after Bob"));
    }

    #[test]
    fn a_race_ends_on_the_results_card() {
        let mut g = Game::new(Phase::Race, 0, 0, 1);
        let input = Input::new(true);
        assert!(screen_text(&g, &input).contains("LAP 1/3"));
        while !g.player_done() && g.race.clock < 500.0 {
            g.run_auto(DT);
        }
        assert!(g.player_done(), "player finished on autopilot");
        g.run_auto(2.0);
        let text = screen_text(&g, &input);
        assert!(text.contains("FINISHED"), "{text}");
        assert!(text.contains("Santa:"), "{text}");
        assert!(text.contains("Bob"));
        assert_eq!(text.matches("Lap ").count(), 3);
    }

    #[test]
    fn after_the_finish_enter_goes_on_to_the_next_course() {
        let mut g = Game::new(Phase::Race, 0, 0, 1);
        let mut input = Input::new(true);
        while !g.player_done() && g.race.clock < 500.0 {
            g.run_auto(DT);
        }
        g.run_auto(2.0);
        assert!(screen_text(&g, &input).contains("Enter: next course"));
        input.cmds.push(Cmd::Confirm);
        g.tick(&mut input);
        assert_eq!(g.phase, Phase::Course, "on to the course page");
        assert_eq!(g.course, 1, "with the next course picked");
        // the last course goes round to the first
        let n = courses().len();
        let mut g = Game::new(Phase::Race, n - 1, 0, 1);
        while !g.player_done() && g.race.clock < 500.0 {
            g.run_auto(DT);
        }
        input.cmds.push(Cmd::Confirm);
        g.tick(&mut input);
        assert_eq!((g.phase, g.course), (Phase::Course, 0));
        // Esc after the finish is the title, R the same course again
        let mut g = Game::new(Phase::Race, 2, 0, 1);
        while !g.player_done() && g.race.clock < 500.0 {
            g.run_auto(DT);
        }
        input.cmds.push(Cmd::Restart);
        g.tick(&mut input);
        assert_eq!((g.phase, g.course), (Phase::Race, 2), "R: the same course");
        assert!(!g.player_done(), "a fresh race");
        while !g.player_done() && g.race.clock < 500.0 {
            g.run_auto(DT);
        }
        input.cmds.push(Cmd::Back);
        g.tick(&mut input);
        assert_eq!(g.phase, Phase::Title, "Esc: the title");
    }

    #[test]
    fn choosing_a_racer_and_racing_as_them() {
        let mut g = Game::new(Phase::Title, 0, 0, 1);
        let mut input = Input::new(true);
        input.cmds.push(Cmd::Confirm);
        g.tick(&mut input);
        assert_eq!(g.phase, Phase::Story, "the story comes first");
        g.t = 30.0;
        let text = screen_text(&g, &input);
        assert!(text.contains("SANTA'S OUT COLD"), "{text}");
        assert!(text.contains("Enter: RACE!"), "{text}");
        // Enter shows the whole page, then moves on
        let mut presses = 0;
        while g.phase == Phase::Story && presses < 12 {
            input.cmds.push(Cmd::Confirm);
            g.tick(&mut input);
            presses += 1;
        }
        assert_eq!(g.phase, Phase::Select, "after {presses} presses");
        input.cmds.extend([Cmd::Right, Cmd::Right]);
        g.tick(&mut input);
        assert_eq!(ROSTER[g.pick].name, "Sprocket");
        assert!(screen_text(&g, &input).contains("Sprocket"));
        input.cmds.push(Cmd::Confirm);
        g.tick(&mut input);
        assert_eq!(g.phase, Phase::Cup, "then the cups");
        assert!(screen_text(&g, &input).contains("Thin Ice"));
        // left of the first cup is the single race
        input.cmds.extend([Cmd::Left]);
        g.tick(&mut input);
        input.cmds.push(Cmd::Confirm);
        g.tick(&mut input);
        assert_eq!(g.phase, Phase::Course, "then the course");
        let text = screen_text(&g, &input);
        assert!(text.contains("The one to learn on"), "{text}");
        input.cmds.extend([Cmd::Left]);
        g.tick(&mut input);
        let (n, last) = (courses().len(), courses().last().unwrap().0);
        assert_eq!(courses()[g.course].0, last, "round to the last");
        assert!(screen_text(&g, &input).contains(&format!("{n} of {n}")));
        input.cmds.push(Cmd::Confirm);
        g.tick(&mut input);
        assert_eq!(g.phase, Phase::Race);
        assert_eq!(g.race.track.name, last);
        assert_eq!(ROSTER[g.pick].name, "Sprocket", "still the racer chosen");
        let p = g.race.player().unwrap();
        assert_eq!(ROSTER[g.race.racers[p].who].name, "Sprocket");
        assert_eq!(g.race.racers[p].place as usize, ROSTER.len(), "the player starts at the back");
        assert!(g.race.racers[0].ai.is_some(), "Bob races as a rival");
    }

    #[test]
    fn the_title_screen_shows_the_rivals_and_the_keys() {
        let mut g = Game::new(Phase::Title, 1, 0, 1);
        let mut input = Input::new(true);
        input.cmds.push(Cmd::Down);
        g.tick(&mut input);
        let text = screen_text(&g, &input);
        assert!(text.contains("Rivals:  Easy"), "{text}");
        assert!(text.contains("F1 or H: help"), "{text}");
    }

    #[test]
    fn f1_opens_the_help_and_closes_it() {
        use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let mut g = Game::new(Phase::Race, 0, 0, 1);
        let mut input = Input::new(true);
        let f1 = KeyEvent::new(KeyCode::F(1), KeyModifiers::NONE);
        input.on_key(f1, Instant::now());
        g.tick(&mut input);
        let text = screen_text(&g, &input);
        assert!(text.contains("HELP") && text.contains("Crevasses"), "{text}");
        input.on_key(f1, Instant::now());
        g.tick(&mut input);
        assert!(!screen_text(&g, &input).contains("Crevasses"));
    }

    #[test]
    fn a_small_window_shows_all_of_the_help_the_course_page_and_the_results() {
        let input = Input::new(false);
        let mut g = Game::new(Phase::Course, 0, 0, 1);
        let text = screen_text_at(&g, &input, 80, 24);
        for part in ["The one to learn on", "No times set here yet", "1 of 10", "Rivals:  Normal", "Enter: race"] {
            assert!(text.contains(part), "{part}: {text}");
        }
        g.help = true;
        let text = screen_text_at(&g, &input, 80, 24);
        assert!(text.contains("HELP") && text.contains("F8 sound"), "{text}");
        let mut g = Game::new(Phase::Race, 0, 0, 1);
        while !g.player_done() && g.race.clock < 500.0 {
            g.run_auto(DT);
        }
        g.run_auto(2.0);
        g.new_best = (true, true);
        let text = screen_text_at(&g, &input, 80, 24);
        assert!(text.contains("FINISHED") && text.contains("Enter: next course"), "{text}");
        assert_eq!(text.matches("NEW RECORD!").count(), 2, "{text}");
    }

    #[test]
    fn times_are_held_against_the_records_but_never_the_autopilots() {
        let mut g = Game::new(Phase::Race, 0, 0, 1);
        g.race.racers[0].lap_times = vec![50.0];
        g.keep_times(0);
        let lap = |g: &Game| g.save.best(Kind::Lap, "Frozen Lake").map(|b| b.time);
        assert_eq!((lap(&g), g.new_best.0, g.flash.is_some()), (Some(50.0), false, false), "a first time is no record broken");
        g.race.racers[0].lap_times.push(48.0);
        g.keep_times(0);
        assert_eq!((lap(&g), g.new_best.0, g.flash.is_some()), (Some(48.0), true, true));
        g.race.autopilot = true;
        g.race.racers[0].lap_times.push(40.0);
        g.keep_times(0);
        assert_eq!(lap(&g), Some(48.0));
        // the records outlive a change of screen, and show on the course page
        g.switch(Phase::Course, 0, &mut Input::new(true));
        assert!(screen_text(&g, &Input::new(true)).contains("Best lap 0:48.00 Bob"));
    }

    fn race_to_the_end(g: &mut Game) {
        while !g.player_done() && g.race.clock < 500.0 {
            g.run_auto(DT);
        }
        g.run_auto(2.0);
    }

    #[test]
    fn a_cup_runs_through_its_races_to_the_podium() {
        let mut input = Input::new(true);
        let press = |g: &mut Game, input: &mut Input, c: Cmd| {
            input.cmds.push(c);
            g.tick(input);
        };
        let mut g = Game::new(Phase::Select, 7, 0, 1);
        press(&mut g, &mut input, Cmd::Confirm);
        press(&mut g, &mut input, Cmd::Right);
        assert_eq!((g.phase, g.cup_pick), (Phase::Cup, 1));
        press(&mut g, &mut input, Cmd::Confirm);
        for (i, name) in CUPS[1].courses.iter().enumerate() {
            assert_eq!((g.phase, g.race.track.name), (Phase::Race, *name));
            assert!(screen_text(&g, &input).contains(&format!("SUGAR CUP {}/3", i + 1)));
            assert_eq!(g.save.course, "The Birch Wood", "the single race's course is kept");
            race_to_the_end(&mut g);
            let text = screen_text_at(&g, &input, 80, 24);
            assert!(text.contains("Enter: cup standings") && text.contains("+10"), "{text}");
            press(&mut g, &mut input, Cmd::Restart);
            assert!(g.player_done(), "a cup race can't be run again once it is over");
            press(&mut g, &mut input, Cmd::Confirm);
            assert_eq!(g.phase, Phase::Standings);
            let text = screen_text_at(&g, &input, 80, 24);
            match CUPS[1].courses.get(i + 1) {
                Some(next) => assert!(text.contains(&format!("Next: {next}")), "{text}"),
                None => assert!(text.contains("The Sugar Cup") && text.contains("Santa:"), "{text}"),
            }
            if i < 2 {
                press(&mut g, &mut input, Cmd::Confirm);
            }
        }
        let run = g.run.clone().unwrap();
        assert_eq!(run.points.iter().sum::<u32>(), 3 * cup::POINTS.iter().sum::<u32>());
        let place = run.place_of(0);
        assert_eq!(g.save.cup_place("The Sugar Cup", "Normal"), Some(place));
        press(&mut g, &mut input, Cmd::Confirm);
        assert_eq!((g.phase, g.cup_pick, g.run.is_none()), (Phase::Cup, 1, true));
        // leaving a cup half way leaves nothing behind
        press(&mut g, &mut input, Cmd::Confirm);
        press(&mut g, &mut input, Cmd::Back);
        press(&mut g, &mut input, Cmd::Back);
        assert_eq!((g.phase, g.run.is_none()), (Phase::Title, true));
    }

    #[test]
    fn hints_are_for_those_who_have_never_finished_a_race() {
        let input = Input::new(true);
        let mut g = Game::new(Phase::Race, 0, 0, 1);
        assert!(screen_text_at(&g, &input, 80, 24).contains("Rocket start"));
        for _ in 0..(6.0 / DT) as usize {
            g.step_race(Controls::default());
        }
        assert_eq!(g.hint(&input), Some("Hold Up to go"));
        g.coach.idle = 0.0;
        g.coach.powder = 1.0;
        assert!(g.hint(&input).unwrap().contains("Deep snow"));
        g.save.record(Kind::Race, "Eggnogg", 140.0, "Bob");
        assert_eq!(g.hint(&input), None);
    }

    /// Two games in one process, over a real connection.
    struct Pair {
        host: Game,
        guest: Game,
        keys: (Input, Input),
    }

    impl Pair {
        /// Tick both until `done`, no faster than the network needs.
        fn until(&mut self, what: &str, done: impl Fn(&Game, &Game) -> bool) {
            let t = Instant::now();
            while !done(&self.host, &self.guest) {
                assert!(t.elapsed().as_secs() < 25, "never got to: {what} (host {:?}, guest {:?}, {:?})", self.host.phase, self.guest.phase, self.guest.notice);
                self.host.race.autopilot = true;
                for _ in 0..8 {
                    self.host.tick(&mut self.keys.0);
                    self.guest.tick(&mut self.keys.1);
                }
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }
        fn host_press(&mut self, c: Cmd) {
            self.keys.0.cmds.push(c);
            self.host.tick(&mut self.keys.0);
        }
        fn guest_press(&mut self, c: Cmd) {
            self.keys.1.cmds.push(c);
            self.guest.tick(&mut self.keys.1);
        }
    }

    #[test]
    #[ignore = "needs a local network that carries broadcasts; run by hand"]
    fn a_host_and_a_guest_race_a_cup_together() {
        let mut p = Pair { host: Game::new(Phase::Title, 0, 0, 1), guest: Game::new(Phase::Title, 0, 0, 1), keys: (Input::new(true), Input::new(true)) };
        (p.host.name, p.guest.name) = (format!("h{}", std::process::id()), "Anna".into());
        (p.host.story_seen, p.guest.story_seen) = (true, true);
        // from the title to the network page
        for c in [Cmd::Right, Cmd::Confirm] {
            p.host_press(c);
            p.guest_press(c);
        }
        assert_eq!((p.host.phase, p.guest.phase), (Phase::Net, Phase::Net));
        p.host_press(Cmd::Confirm);
        assert_eq!(p.host.phase, Phase::Select);
        let name = p.host.name.clone();
        let row = |g: &Game| match g.link.as_deref() {
            Some(Link::Browse(b)) => b.found.iter().position(|f| f.beacon.name == name),
            _ => None,
        };
        p.until("finding the host", |_, g| row(g).is_some());
        p.guest.net_row = row(&p.guest).unwrap() + 1;
        p.guest_press(Cmd::Confirm);
        p.until("the guest being let in", |_, g| g.phase == Phase::Select);
        assert_eq!(ROSTER[p.guest.pick].name, "Holly", "Bob is the host's");
        // round to Befana, past Bob
        p.guest_press(Cmd::Left);
        assert_eq!(ROSTER[p.guest.pick].name, "Befana");
        p.until("the host hearing the choice", |h, _| h.taken() == [7]);
        // the Sugar Cup
        p.host_press(Cmd::Confirm);
        p.host_press(Cmd::Right);
        p.until("the guest hearing the cup", |_, g| screen_text(g, &Input::new(true)).contains("looking at The Sugar Cup"));
        p.host_press(Cmd::Confirm);
        for (i, course) in CUPS[1].courses.iter().enumerate() {
            p.until("the guest in the race", |_, g| g.phase == Phase::Race && g.race.track.name == *course);
            let text = screen_text(&p.guest, &Input::new(true));
            assert!(text.contains(&format!("SUGAR CUP {}/3", i + 1)) && text.contains("Anna"), "{text}");
            // the race goes on whatever the host has open
            if i == 0 {
                // and anyone who tries to join it is told why they can't
                let addr = match p.host.link.as_deref() {
                    Some(Link::Host(h)) => h.id.as_ref().unwrap().parse::<iroh::EndpointId>().unwrap(),
                    _ => unreachable!(),
                };
                let mut late = Game::new(Phase::Title, 0, 0, 1);
                late.browse(None);
                let t = Instant::now();
                let found = loop {
                    assert!(t.elapsed().as_secs() < 10, "the late one never found the race");
                    late.tick(&mut Input::new(true));
                    if let Some(Link::Browse(b)) = late.link.as_deref() {
                        if let Some(f) = b.found.iter().find(|f| f.beacon.id == addr) {
                            break f.addr();
                        }
                    }
                    std::thread::sleep(std::time::Duration::from_millis(5));
                };
                late.join(found);
                let late = std::cell::RefCell::new(late);
                p.until("the late one being turned away", |_, _| {
                    late.borrow_mut().tick(&mut Input::new(true));
                    late.borrow().notice.is_some()
                });
                assert_eq!(late.borrow().notice.as_deref(), Some("a race is on; join when it ends"));
                p.host_press(Cmd::Back);
                let at = p.host.race.clock;
                p.until("the race going on", |h, _| h.race.clock > at + 1.0);
                p.host_press(Cmd::Confirm);
            }
            p.until("the host's finish", |h, _| h.player_done());
            if let Some((who, _)) = p.host.waiting() {
                assert_eq!(who, "Anna");
                p.host_press(Cmd::Confirm);
                assert_eq!(p.host.phase, Phase::Race, "the host waits");
            }
            p.until("both finishing", |h, g| h.waiting().is_none() && g.player_done());
            p.host_press(Cmd::Confirm);
            assert_eq!(p.host.phase, Phase::Standings);
            p.until("the guest at the standings", |_, g| g.phase == Phase::Standings);
            assert_eq!(p.host.run, p.guest.run);
            p.host_press(Cmd::Confirm);
        }
        let place = p.guest.save.cup_place("The Sugar Cup", "Normal");
        assert!(place.is_some_and(|x| (1..=8).contains(&x)), "the guest keeps their own place");
        assert_eq!(p.host.phase, Phase::Cup);
        p.until("the guest back with the racers", |_, g| g.phase == Phase::Select);
        assert_eq!(p.guest.pick, 7);
        // the host closes: the guest is told
        p.host_press(Cmd::Back);
        p.host_press(Cmd::Back);
        assert_eq!(p.host.phase, Phase::Net);
        p.until("the guest hearing the host go", |_, g| g.phase == Phase::Net);
        assert_eq!(p.guest.notice.as_deref(), Some("the host has gone"));
    }
}
