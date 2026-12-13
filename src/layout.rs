const EN: &str = r#"`qwertyuiop[]asdfghjkl;'zxcvbnm,./~QWERTYUIOP{}ASDFGHJKL:"ZXCVBNM<>?@#$^&|"#;
const RU: &str = r#"ёйцукенгшщзхъфывапролджэячсмитьбю.ЁЙЦУКЕНГШЩЗХЪФЫВАПРОЛДЖЭЯЧСМИТЬБЮ,"№;:?/"#;

pub fn convert(s: &str, russian_layout: bool) -> (String, bool) {
    let mut en = 0;
    let mut ru = 0;
    for c in s.chars() {
        if c.is_ascii_alphabetic() {
            en += 1
        } else if RU.contains(c) && c.is_alphabetic() {
            ru += 1
        }
    }
    let to_ru = if en == ru { !russian_layout } else { en > ru };
    let table: std::collections::HashMap<_, _> = if to_ru {
        EN.chars().zip(RU.chars()).collect()
    } else {
        RU.chars().zip(EN.chars()).collect()
    };
    (
        s.chars()
            .map(|c| table.get(&c).copied().unwrap_or(c))
            .collect(),
        to_ru,
    )
}

#[test]
fn keyboard() {
    assert_eq!(EN.chars().count(), RU.chars().count());
    for (a, b) in [
        ("Ghbdtn? vbh!", "Привет, мир!"),
        ("Hello, World!", "Руддщб Цщкдв!"),
        ("~;[. 123", "Ёжхю 123"),
        ("abc\r\n🙂", "фис\r\n🙂"),
    ] {
        assert_eq!(convert(a, false).0, b);
        assert_eq!(convert(b, true).0, a);
    }
}
