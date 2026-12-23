//! The cups: courses that belong together, raced one after another for
//! points. Every racer scores by place in every race; the most points after
//! the last race wins the cup.

use crate::roster::ROSTER;
use serde::{Deserialize, Serialize};

pub struct Cup {
    pub name: &'static str,
    /// For the corner of the race screen.
    pub short: &'static str,
    pub about: &'static str,
    /// Course names, in the order they are raced.
    pub courses: &'static [&'static str],
}

pub const CUPS: [Cup; 3] = [
    Cup {
        name: "The Ice Cup",
        short: "ICE CUP",
        about: "Out on the ice, and up where it never melts.",
        courses: &["Frozen Lake", "Thin Ice", "The Fjord", "The Glacier"],
    },
    Cup {
        name: "The Sugar Cup",
        short: "SUGAR CUP",
        about: "Eggnog, candy canes and gingerbread. Mind your teeth.",
        courses: &["Eggnogg", "Candy Cane Forest", "Gingerbread Village"],
    },
    Cup {
        name: "The Homeward Cup",
        short: "HOMEWARD CUP",
        about: "Through the woods and the market, back to Santa's workshop.",
        courses: &["The Birch Wood", "The Night Market", "The Workshop"],
    },
];

/// Points for each place.
pub const POINTS: [u32; ROSTER.len()] = [10, 8, 6, 5, 4, 3, 2, 1];

pub fn points_for(place: u8) -> u32 {
    POINTS.get((place as usize).wrapping_sub(1)).copied().unwrap_or(0)
}

/// The cup a course belongs to.
pub fn of_course(name: &str) -> Option<&'static Cup> {
    CUPS.iter().find(|c| c.courses.contains(&name))
}

/// A course's number in the game's list.
pub fn course_index(name: &str) -> usize {
    crate::course::all().iter().position(|c| c.name == name).unwrap_or(0)
}

/// A cup being raced.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Run {
    pub cup: usize,
    /// Races finished.
    pub done: usize,
    /// Points so far, and from the latest race, by roster index.
    pub points: [u32; ROSTER.len()],
    pub gained: [u32; ROSTER.len()],
}

impl Run {
    pub fn new(cup: usize) -> Run {
        Run { cup, done: 0, points: [0; ROSTER.len()], gained: [0; ROSTER.len()] }
    }

    pub fn cup(&self) -> &'static Cup {
        &CUPS[self.cup]
    }

    pub fn over(&self) -> bool {
        self.done >= self.cup().courses.len()
    }

    /// The course to race next, by its number in the game's list.
    pub fn next_course(&self) -> Option<usize> {
        self.cup().courses.get(self.done).map(|n| course_index(n))
    }

    /// Hand out a race's points: (roster index, place) for everyone.
    pub fn score(&mut self, places: impl Iterator<Item = (usize, u8)>) {
        for (who, place) in places {
            self.gained[who] = points_for(place);
            self.points[who] += self.gained[who];
        }
        self.done += 1;
    }

    /// Roster indices, the leader first. Level on points, whoever did
    /// better in the latest race is ahead.
    pub fn standings(&self) -> Vec<usize> {
        let mut order: Vec<usize> = (0..ROSTER.len()).collect();
        order.sort_by_key(|&i| std::cmp::Reverse((self.points[i], self.gained[i])));
        order
    }

    pub fn place_of(&self, who: usize) -> u8 {
        self.standings().iter().position(|&i| i == who).map_or(0, |p| p as u8 + 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_course_belongs_to_one_cup_of_three_or_four() {
        for c in crate::course::all() {
            assert_eq!(CUPS.iter().filter(|k| k.courses.contains(&c.name)).count(), 1, "{}", c.name);
        }
        for k in &CUPS {
            assert!((3..=4).contains(&k.courses.len()), "{}", k.name);
            for c in k.courses {
                assert!(crate::course::all().iter().any(|x| x.name == *c), "{c}");
            }
        }
    }

    #[test]
    fn points_add_up_and_the_latest_race_breaks_a_tie() {
        let mut r = Run::new(1);
        // racer 0 wins, 1 second; then the other way round
        r.score((0..8).map(|i| (i, i as u8 + 1)));
        assert_eq!((r.points[0], r.points[7], r.place_of(0)), (10, 1, 1));
        r.score([(0, 2), (1, 1), (2, 3), (3, 4), (4, 5), (5, 6), (6, 7), (7, 8)].into_iter());
        assert_eq!((r.points[0], r.points[1]), (18, 18));
        assert_eq!((r.place_of(1), r.place_of(0)), (1, 2));
        assert!(!r.over());
        assert_eq!(r.next_course(), Some(course_index("Gingerbread Village")));
        r.score((0..8).map(|i| (i, i as u8 + 1)));
        assert!(r.over());
        assert_eq!(r.next_course(), None);
    }
}
