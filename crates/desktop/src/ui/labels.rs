//! Russian labels shared by the staff, keyboard and dictionary. Data only; no
//! page invents its own naming.

pub const NOTE_NAMES: [&str; 12] = [
    "До",
    "До#",
    "Ре",
    "Ре#",
    "Ми",
    "Фа",
    "Фа#",
    "Соль",
    "Соль#",
    "Ля",
    "Ля#",
    "Си",
];

/// `До3`, `Фа#4` — scientific pitch notation with the MIDI octave offset.
pub fn pitch_name_ru(pitch: u8) -> String {
    format!(
        "{}{}",
        NOTE_NAMES[(pitch % 12) as usize],
        pitch as i16 / 12 - 1
    )
}

/// Physical QWERTY labels from the prototype's two-octave keybed.
pub const KEY_LABELS: [&str; 24] = [
    "Z", "S", "X", "D", "C", "V", "G", "B", "H", "N", "J", "M", "Q", "2", "W", "3", "E", "R", "5",
    "T", "6", "Y", "7", "U",
];

pub fn key_label(pitch: u8, low: u8) -> Option<&'static str> {
    pitch
        .checked_sub(low)
        .and_then(|i| KEY_LABELS.get(i as usize))
        .copied()
}

/// Human names for control literals. Exact text is never substituted.
pub fn literal_display(text: &str) -> String {
    match text {
        " " => "Пробел".into(),
        "\n" => "Новая строка".into(),
        "\r" => "Возврат каретки".into(),
        "\t" => "Табуляция".into(),
        "\u{00a0}" => "Неразрывный пробел".into(),
        "" => "Пустая строка".into(),
        other => other.to_string(),
    }
}

pub fn engine_state_ru(state: pianosteno_engine::EngineState) -> &'static str {
    use pianosteno_engine::EngineState;
    match state {
        EngineState::Idle => "ожидание",
        EngineState::AwaitCell => "ждёт ячейку",
        EngineState::Collecting => "собирает жест",
        EngineState::Recovery => "восстановление",
        EngineState::Finished => "завершено",
    }
}

pub fn delivery_ru(d: pianosteno_ime_proto::Delivery) -> &'static str {
    use pianosteno_ime_proto::Delivery;
    match d {
        Delivery::None => "нет",
        Delivery::Submitted => "передано в приложение",
        Delivery::Rejected => "отклонено приложением",
        Delivery::Unknown => "неизвестно — проверьте документ",
    }
}

pub fn hand_label(hand: pianosteno_model::Hand) -> &'static str {
    match hand {
        pianosteno_model::Hand::Left => "ЛР",
        pianosteno_model::Hand::Right => "ПР",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pitch_names_use_scientific_octaves() {
        assert_eq!(pitch_name_ru(21), "Ля0");
        assert_eq!(pitch_name_ru(48), "До3");
        assert_eq!(pitch_name_ru(60), "До4");
        assert_eq!(pitch_name_ru(108), "До8");
    }

    #[test]
    fn keybed_labels_cover_two_octaves_from_the_low_key() {
        assert_eq!(key_label(48, 48), Some("Z"));
        assert_eq!(key_label(59, 48), Some("M"));
        assert_eq!(key_label(60, 48), Some("Q"));
        assert_eq!(key_label(71, 48), Some("U"));
        assert_eq!(key_label(72, 48), None);
        assert_eq!(key_label(47, 48), None);
    }

    #[test]
    fn control_literals_are_named_not_changed() {
        assert_eq!(literal_display(" "), "Пробел");
        assert_eq!(literal_display("я"), "я");
    }
}
