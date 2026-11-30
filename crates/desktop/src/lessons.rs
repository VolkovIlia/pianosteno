//! Lesson catalog. Titles and targets are data, not marketing: later profiles
//! are not certified, so a lesson is never presented as locked.

use pianosteno_learning::Stage;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lesson {
    pub id: &'static str,
    pub title: &'static str,
    pub eyebrow: &'static str,
    pub target: &'static str,
    pub stage: Stage,
}

pub const LESSONS: &[Lesson] = &[
    Lesson {
        id: "l0-first-word",
        title: "Первое слово",
        eyebrow: "Урок 01 / основы",
        target: "я",
        stage: Stage::L0,
    },
    Lesson {
        id: "l0-space",
        title: "Пробел и фраза",
        eyebrow: "Урок 02 / пробел",
        target: "я не",
        stage: Stage::L0,
    },
    Lesson {
        id: "l1-sentence",
        title: "Ячейки и простая каденция",
        eyebrow: "Упражнение 1 · обе руки",
        target: "я не знаю.",
        stage: Stage::L1,
    },
    Lesson {
        id: "l1-punct",
        title: "Пунктуация",
        eyebrow: "Упражнение 2 · каденция",
        target: "Привет, мир!",
        stage: Stage::L1,
    },
];

#[cfg(test)]
pub fn by_id(id: &str) -> Option<&'static Lesson> {
    LESSONS.iter().find(|l| l.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_target_is_encodable_reference_text() {
        let rows = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/frequency_sample.tsv"
        ))
        .unwrap();
        let lexicon = pianosteno_stenocode::Lexicon::reference_from_rows(
            &pianosteno_stenocode::parse_frequency_tsv(&rows),
        )
        .unwrap();
        let codec = pianosteno_stenocode::Codec::new(lexicon).unwrap();
        for l in LESSONS {
            let (digits, _) = codec.encode_body(l.target, 0).unwrap();
            assert!(!digits.is_empty(), "{}", l.id);
        }
    }

    #[test]
    fn ids_are_unique_and_resolvable() {
        for l in LESSONS {
            assert_eq!(by_id(l.id).map(|x| x.title), Some(l.title));
        }
        assert!(by_id("nope").is_none());
    }
}
