// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! What the crew are called. The game makes a name as somebody boards (BoardCrew and the like, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:6684-6830, by AuNaming::Person,
//! src/lib/atom/core/aunaming.cpp:66-74): out of the name list that their empire has chosen, else out of "Classic" (src/lib/util/resources/data/namelists/classic.txt), whatever their race. Here nobody has an empire, so it is Classic:
//! one made-up word of two to four syllables, no list of names, and the same for women and men.
//!
//! **Ours:** the throws come from the berth (its part's number and whom it is for), not from chance, so the same berth has the same person at every start, whatever the design is called. The dice of the crew's thoughts aren't touched.

use super::dice::Dice;
use super::Role;
use crate::format::parts::PartId;

/// What they are called.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Named {
    /// DaNpc::Name (OpenShoresMain@063e763 src/lib/atom/entities/actors/danpc.cpp:847-853): the short rank and the name, as over a chat line and in every list.
    pub name: String,
    /// CrewName (:841-845): as a superior calls them.
    pub called: String,
}

/// DaNpc::RankAbbr and RankCrew (danpc.cpp:10614-10721). **Everybody is of rank 1, the second:** their training is topped up to the first promotion as they board (InitTraining, :11189-11296), whatever their station, and more
/// comes with hours at work alone.
fn rank(role: Role) -> Option<[&'static str; 2]> {
    match role {
        Role::Officer => Some(["LTJG", "Lieutenant JG"]),
        Role::Crew => Some(["PO", "Petty Officer"]),
        Role::Troop => Some(["Cpl", "Corporal"]),
        Role::Passenger => None,
    }
}

/// Who has this berth.
pub fn named(berth: PartId, role: Role) -> Named {
    // FNV-1a.
    let seed = role.name().bytes().chain(berth.0.to_le_bytes()).fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    let mut dice = Dice::seeded(seed);
    let word = capital(&word(&mut dice));
    match rank(role) {
        Some(ranks) => {
            let [name, called] = ranks.map(|r| format!("{r} {word}"));
            Named { name, called }
        }
        None => {
            // MsMr (dacreature.h:1102-1126): which of the two, and one in two has a spouse (danpc.cpp:11205-11209).
            let woman = dice.roll(1, 2, -1) == 0;
            let title = if !woman { "Mr" } else if dice.roll(1, 100, 0) < 50 { "Mrs" } else { "Miss" };
            let name = format!("{title} {word}");
            Named { called: name.clone(), name }
        }
    }
}

const VOWELS: &str = "aeiou";
const BEFORE: [&str; 21] = ["b", "c", "d", "f", "g", "h", "j", "k", "l", "m", "n", "p", "qu", "r", "s", "t", "v", "w", "x", "y", "z"];
const AFTER: &str = "bcdfghjklmnprstvwxyz";

/// The list's three tables of syllables (cv, vc, cvc), which are every one there can be of these letters but those that begin with "quu", "quy" and "yy".
fn syllables() -> [Vec<String>; 3] {
    let is_said = |s: &String| !["quu", "quy", "yy"].iter().any(|no| s.starts_with(no));
    let open = BEFORE.iter().flat_map(|b| "aeiouy".chars().map(move |v| format!("{b}{v}"))).filter(is_said).collect();
    let shut = VOWELS.chars().flat_map(|v| AFTER.chars().map(move |a| format!("{v}{a}"))).collect();
    let both = BEFORE.iter().flat_map(|b| VOWELS.chars().flat_map(move |v| AFTER.chars().map(move |a| format!("{b}{v}{a}")))).filter(is_said).collect();
    [open, shut, both]
}

/// AuNameList::Word (src/lib/util/aunamelist.cpp:556-593): how many syllables, of which kind each, and then the syllables.
fn word(dice: &mut Dice) -> String {
    let tables = syllables();
    let many = match dice.roll(1, 100, -1) {
        ..15 => 4,
        15..50 => 2,
        _ => 3,
    };
    let mut place = 3_i32.pow(many);
    let pattern = dice.roll(1, place as u32, -1);
    let mut out = String::new();
    for _ in 0..many {
        place /= 3;
        let table = &tables[(pattern / place % 3) as usize];
        out += &table[dice.roll(1, table.len() as u32, -1) as usize];
    }
    out
}

fn capital(word: &str) -> String {
    let mut letters = word.chars();
    letters.next().map_or(String::new(), |c| c.to_uppercase().chain(letters).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tables_are_as_long_as_the_games() {
        assert_eq!(syllables().map(|t| t.len()), [123, 100, 2080]);
        assert!(!syllables()[0].contains(&"yy".to_owned()) && syllables()[2].contains(&"quib".to_owned()));
    }

    #[test]
    fn a_word_is_put_together_as_the_games_from_the_same_throws() {
        // Two syllables, the second kind and then the first: "ab", "ba".
        assert_eq!(word(&mut Dice::given(vec![15, 3, 0, 0])), "abba");
        // Four, the third kind each time.
        assert_eq!(word(&mut Dice::given(vec![14, 80, 0, 0, 0, 2079])), "babbabbabzuz");
    }

    #[test]
    fn a_berth_has_the_same_person_each_time_and_another_berth_another() {
        let of = |berth, role| named(PartId(berth), role);
        assert_eq!(of(7, Role::Officer), of(7, Role::Officer));
        let word = |n: &Named| n.name.split(' ').nth(1).unwrap().to_owned();
        let officer = of(7, Role::Officer);
        assert_eq!((officer.name.clone(), officer.called.clone()), (format!("LTJG {}", word(&officer)), format!("Lieutenant JG {}", word(&officer))));
        assert_ne!(word(&of(7, Role::Crew)), word(&of(8, Role::Crew)));
        assert_ne!(word(&of(7, Role::Crew)), word(&officer));
        let titles: std::collections::BTreeSet<String> = (0..60).map(|b| of(b, Role::Passenger).name.split(' ').next().unwrap().to_owned()).collect();
        assert_eq!(titles.into_iter().collect::<Vec<_>>(), ["Miss", "Mr", "Mrs"]);
    }
}
