//! Small, deterministic acceptance corpus; not a general linguistic accuracy estimate.
use notesys_grammar::{Checker, Group, Lang, Options};

const PUNCTUATION: &[(Lang, &str, &str, &str)] = &[
    (
        Lang::En,
        "We bought apples,, pears and plums.",
        "We bought apples, pears and plums.",
        ",,",
    ),
    (
        Lang::De,
        "Wir kaufen Äpfel,, Birnen und Pflaumen.",
        "Wir kaufen Äpfel, Birnen und Pflaumen.",
        ",,",
    ),
    (
        Lang::Fr,
        "Nous achetons des pommes,, des poires et des prunes.",
        "Nous achetons des pommes, des poires et des prunes.",
        ",,",
    ),
    (
        Lang::Es,
        "Compramos manzanas,, peras y ciruelas.",
        "Compramos manzanas, peras y ciruelas.",
        ",,",
    ),
    (
        Lang::It,
        "Compriamo mele,, pere e prugne.",
        "Compriamo mele, pere e prugne.",
        ",,",
    ),
    (
        Lang::Pt,
        "Compramos maçãs,, peras e ameixas.",
        "Compramos maçãs, peras e ameixas.",
        ",,",
    ),
    (
        Lang::Nl,
        "We kopen appels,, peren en pruimen.",
        "We kopen appels, peren en pruimen.",
        ",,",
    ),
    (
        Lang::Pl,
        "Kupujemy jabłka,, gruszki i śliwki.",
        "Kupujemy jabłka, gruszki i śliwki.",
        ",,",
    ),
    (
        Lang::Ru,
        "Мы купили яблоки,, груши и сливы.",
        "Мы купили яблоки, груши и сливы.",
        ",,",
    ),
    (
        Lang::Tr,
        "Elma,, armut ve erik aldık.",
        "Elma, armut ve erik aldık.",
        ",,",
    ),
    (
        Lang::Af,
        "Ons koop appels,, pere en pruime.",
        "Ons koop appels, pere en pruime.",
        ",,",
    ),
    (
        Lang::Ar,
        "اشترينا تفاحًا،، وكمثرى.",
        "اشترينا تفاحًا، وكمثرى.",
        "،،",
    ),
    (
        Lang::Ur,
        "ہم نے سیب،، ناشپاتی اور آلو بخارے خریدے۔",
        "ہم نے سیب، ناشپاتی اور آلو بخارے خریدے۔",
        "،،",
    ),
    (
        Lang::Hi,
        "हमने सेब,, नाशपाती और आलूबुखारे खरीदे।",
        "हमने सेब, नाशपाती और आलूबुखारे खरीदे।",
        ",,",
    ),
    (
        Lang::Pa,
        "ਅਸੀਂ ਸੇਬ,, ਨਾਸ਼ਪਾਤੀਆਂ ਅਤੇ ਆਲੂਬੁਖਾਰੇ ਖਰੀਦੇ।",
        "ਅਸੀਂ ਸੇਬ, ਨਾਸ਼ਪਾਤੀਆਂ ਅਤੇ ਆਲੂਬੁਖਾਰੇ ਖਰੀਦੇ।",
        ",,",
    ),
    (
        Lang::Ta,
        "நாங்கள் ஆப்பிள்,, பேரிக்காய் வாங்கினோம்.",
        "நாங்கள் ஆப்பிள், பேரிக்காய் வாங்கினோம்.",
        ",,",
    ),
    (
        Lang::Te,
        "మేము ఆపిల్,, పియర్ పండ్లు కొన్నాము.",
        "మేము ఆపిల్, పియర్ పండ్లు కొన్నాము.",
        ",,",
    ),
    (
        Lang::Ja,
        "りんご、、梨を買いました。",
        "りんご、梨を買いました。",
        "、、",
    ),
    (
        Lang::Ko,
        "사과,, 배를 샀습니다.",
        "사과, 배를 샀습니다.",
        ",,",
    ),
    (
        Lang::Zh,
        "我们买了苹果，，梨和李子。",
        "我们买了苹果，梨和李子。",
        "，，",
    ),
];

#[test]
fn multilingual_punctuation_span_and_correction_are_exact() {
    let mut checker = Checker::default();
    assert_eq!(PUNCTUATION.len(), Lang::ALL.len());
    for &(lang, bad, good, mark) in PUNCTUATION {
        let found = checker.check_as(bad, lang);
        let finding = found
            .iter()
            .find(|finding| finding.rule == "mark_twice")
            .unwrap_or_else(|| {
                panic!(
                    "{}: missing double punctuation finding: {found:?}",
                    lang.code()
                )
            });
        assert_eq!(&bad[finding.range.clone()], mark, "{}", lang.code());
        assert_eq!(finding.group, Group::Marks);
        let mut fixed = bad.to_owned();
        fixed.replace_range(finding.range.clone(), &finding.to[0]);
        assert_eq!(fixed, good, "{}", lang.code());
        let control = checker.check_as(good, lang);
        assert!(
            !control.iter().any(|finding| finding.rule == "mark_twice"),
            "{}",
            lang.code()
        );
        for (source, results) in [(bad, &found), (good, &control)] {
            for result in results {
                assert!(
                    source.get(result.range.clone()).is_some(),
                    "invalid range {}",
                    lang.code()
                );
            }
        }
    }
}

#[test]
fn cache_churn_options_and_unicode_stress() {
    let mut checker = Checker::default();
    for i in 0..24_000 {
        let (lang, bad, _, _) = PUNCTUATION[i % PUNCTUATION.len()];
        let text = format!("{bad} https://example.invalid/{i} 12345");
        let first = checker.check(&text, Some(lang));
        let cached = checker.check(&text, Some(lang));
        assert_eq!(first, cached);
        assert!(cached.iter().all(|f| text.get(f.range.clone()).is_some()));
    }
    let options = Options {
        groups_off: vec![Group::Marks],
        ..Default::default()
    };
    checker.set_options(&options);
    for &(lang, bad, _, _) in PUNCTUATION {
        assert!(
            checker
                .check_as(bad, lang)
                .iter()
                .all(|f| f.group != Group::Marks)
        );
    }
    let huge = "文".repeat(100_000);
    assert!(checker.check(&huge, None).is_empty());
    assert!(checker.check_as(&huge, Lang::Zh).is_empty());
}

#[test]
fn deterministic_adversarial_unicode_does_not_panic_or_split_codepoints() {
    let mut checker = Checker::default();
    let pieces = [
        "a",
        "…",
        "ß",
        "é",
        "क्",
        "ਪੰ",
        "🌱",
        "اَ",
        "文",
        "。",
        "\0",
        "\r\n",
        "\u{200d}",
        "\u{202e}",
        " (",
        "]",
        ",,",
        "\t",
        "https://x.invalid/a(",
        "'",
    ];
    let mut seed = 0x1234_5678_9abc_def0u64;
    for i in 0..3000 {
        let lang = Lang::ALL[i % Lang::ALL.len()];
        let mut text = String::new();
        for _ in 0..(i % 97 + 1) {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            text.push_str(pieces[(seed as usize) % pieces.len()]);
        }
        let mut previous_end = 0;
        for f in checker.check_as(&text, lang) {
            assert!(text.get(f.range.clone()).is_some());
            assert!(f.range.start >= previous_end);
            previous_end = f.range.end;
        }
    }
}

#[test]
fn multilingual_agreement_orthography_and_spelling_generalize() {
    let mut checker = Checker::default();
    // Fresh paired checks across all 20 languages (distinct from holdout_corpus.tsv).
    let paired: &[(Lang, &str, &str)] = &[
        (
            Lang::En,
            "Recieve the updated draft today.",
            "Receive the updated draft today.",
        ),
        (
            Lang::De,
            "Die Lampe hängt über den Tisch.",
            "Die Lampe hängt über dem Tisch.",
        ),
        (
            Lang::Fr,
            "Les voisins parle dans la cour.",
            "Les voisins parlent dans la cour.",
        ),
        (
            Lang::Es,
            "La ventana está abierto.",
            "La ventana está abierta.",
        ),
        (
            Lang::It,
            "Noi è arrivati presto stamattina.",
            "Noi siamo arrivati presto stamattina.",
        ),
        (
            Lang::Pt,
            "As alunas estuda na biblioteca.",
            "As alunas estudam na biblioteca.",
        ),
        (
            Lang::Nl,
            "Wij heb een nieuwe tafel gekocht.",
            "Wij hebben een nieuwe tafel gekocht.",
        ),
        (
            Lang::Af,
            "Ons was gister huis toe gegaan.",
            "Ons het gister huis toe gegaan.",
        ),
        (
            Lang::Pl,
            "Ona poszłem do sklepu rano.",
            "Ona poszła do sklepu rano.",
        ),
        (
            Lang::Ru,
            "Она написал длинное письмо.",
            "Она написала длинное письмо.",
        ),
        (
            Lang::Tr,
            "Bugün herkez erken geldi.",
            "Bugün herkes erken geldi.",
        ),
        (
            Lang::Ar,
            "هذا المدرسة قريبة من البيت.",
            "هذه المدرسة قريبة من البيت.",
        ),
        (Lang::Ur, "میں بازار جا رہا ہے۔", "میں بازار جا رہا ہوں۔"),
        (Lang::Hi, "मैं सुबह जल्दी उठता है।", "मैं सुबह जल्दी उठता हूँ।"),
        (Lang::Pa, "ਮੈਂ ਅੱਜ ਘਰ ਜਾ ਰਿਹਾ ਹੈ।", "ਮੈਂ ਅੱਜ ਘਰ ਜਾ ਰਿਹਾ ਹਾਂ।"),
        (Lang::Ta, "அவன் நாளை வருகிறேன்.", "அவன் நாளை வருகிறான்."),
        (Lang::Te, "నేను పని చేస్తున్నావు.", "నేను పని చేస్తున్నాను."),
        (Lang::Ja, "部屋でで本を読みます。", "部屋で本を読みます。"),
        (Lang::Ko, "내일 다시 갈께요.", "내일 다시 갈게요."),
        (
            Lang::Zh,
            "大家必须按部就班，不能走头无路。",
            "大家必须按部就班，不能走投无路。",
        ),
    ];
    for &(lang, bad, good) in paired {
        let found = checker.check_as(bad, lang);
        assert!(
            found.iter().any(|f| f.to.first().is_some_and(|r| {
                let mut fixed = bad.to_owned();
                fixed.replace_range(f.range.clone(), r);
                fixed == good
            })),
            "{}: expected first fix to yield {good:?}, got {found:?}",
            lang.code()
        );
        let control = checker.check_as(good, lang);
        assert!(
            control.is_empty(),
            "{}: unexpected clean control findings for {good:?}: {control:?}",
            lang.code()
        );
    }

    // Explicit German two-way preposition ranking: static -> dem first, motion -> den first.
    let de_static = checker.check_as("Das Buch liegt auf den Tisch.", Lang::De);
    assert_eq!(
        de_static
            .first()
            .and_then(|f| f.to.first())
            .map(String::as_str),
        Some("dem"),
        "de static: {de_static:?}"
    );
    let de_motion = checker.check_as("Ich lege das Buch auf dem Tisch.", Lang::De);
    assert_eq!(
        de_motion
            .first()
            .and_then(|f| f.to.first())
            .map(String::as_str),
        Some("den"),
        "de motion: {de_motion:?}"
    );

    // Explicit clean controls for false-positive classes we fixed.
    for (lang, text) in [
        (
            Lang::En,
            "Carnot used two isotherms and two adiabats; no reversible cycle rejects less heat.",
        ),
        (Lang::En, "Lorentz derived the factor."),
        (Lang::De, "Ich hänge das Bild über den Tisch."),
        (Lang::Ur, "میں نے کتاب پڑھی ہے۔"),
        (Lang::Ur, "آپ سب کا شکریہ ہے۔"),
        (Lang::Hi, "हम सब का घर बड़ा है।"),
        (Lang::Pa, "ਮੈਂ ਨੇ ਕਿਤਾਬ ਪੜ੍ਹੀ ਹੈ।"),
        (Lang::Pa, "ਤੁਸੀਂ ਸਭ ਦਾ ਧੰਨਵਾਦ ਹੈ।"),
        (Lang::Ta, "நன்றாகப் பார்த்தாள்."),
    ] {
        let found = checker.check_as(text, lang);
        assert!(
            found.is_empty(),
            "{}: expected clean control for {text:?}, got {found:?}",
            lang.code()
        );
    }
}
