//! Which language a paragraph is written in: the script first, then the small words.

use crate::Lang;

/// Small words that are frequent in one language and rare in the others.
pub fn small_words(lang: Lang) -> &'static str {
    match lang {
        Lang::En => {
            " the of and to in is was that it for with as his he be on are this but from they you we have has not at by an or were their which would there been will she if my what when who can do does all your more its our them could should than then about into how because these those him her me i a so out up just like time some only no yes did had being where after before while each any many much most other very don n't 's 'm 're 've 'll 'd get go see know think want make please yesterday tomorrow today two three new good great here never always soon now send bought went came "
        }
        Lang::De => {
            " der die das und ist nicht ein eine ich zu den mit sich des dem auf für von im wir sie es er auch dass daß war hat haben sind wird werden einen einem einer als aus bei nach wie über kann oder aber wenn noch nur mein dein unser ihr euch uns mir dir mich dich sein seine keine kein diese dieser dieses durch man schon mehr sehr was wo wer weil zum zur vom beim am um bis gegen ohne vor hier dann bin bist seid habe hast muss müssen will soll sollte können konnte wurde wurden waren hatte hatten immer wieder doch ja nein gibt alle viele so an ob heute gestern morgen "
        }
        Lang::Fr => {
            " le la les des et est une un du que qui dans pour pas ne sur il elle ce cette ces avec plus par je tu nous vous ils elles sont au aux mais ou où leur son sa ses mon ma mes été être avoir fait comme tout tous si bien même très l' d' qu' n' s' j' c' m' t' était ont a en y quand sans se hier demain aujourd'hui toujours jamais deux trois bon bonne grand petit "
        }
        Lang::Es => {
            " el la los las de y que en un una es por con para no se lo del al como más pero su sus le les este esta estos estas ese esa son está están fue ser hay muy ya también cuando porque sin sobre todo todos yo tú él ella nosotros me te mi qué cómo dónde quién han ha he si hasta desde donde entre ayer mañana hoy siempre nunca dos tres bueno buena gran nuevo "
        }
        Lang::It => {
            " il lo la i gli le di e che è un una uno per non con del della dei delle degli nel nella al alla dal sono ha hanno ho mi ti si ci vi ma come più anche questo questa questi queste quello quella l' d' un' dell' all' nell' essere stato perché molto se io tu lui lei noi voi loro suo sua cosa quando dove tutto tutti in su tra fra due tre ancora sempre bene buon buono buona già può ogni senza dopo prima poi qui oggi ieri domani molti molte "
        }
        Lang::Pt => {
            " o a os as de e que em um uma é do da dos das no na nos nas para por com não se mais como mas ao aos à às seu sua seus suas ele ela eles elas eu você nós foi ser são está estão tem têm muito também quando já isso este esta esse essa pelo pela até sem onde porque me meu minha ontem amanhã hoje sempre nunca dois duas três bom boa novo nova grande pequeno "
        }
        Lang::Nl => {
            " de het een en van ik je dat die in is niet zijn op te aan met voor er maar om hij ze we wij zij was ook als bij nog naar dan heeft hebben had deze dit wordt worden door uit over tot jij jullie ons onze mijn hun haar geen wel zo kan kunnen moet zou veel meer werd waar wat hoe wie omdat wil wilt heb hebt morgen gisteren vandaag thuis hele nieuwe mooie dag tijd jaar goed groot klein altijd nooit nu hier "
        }
        Lang::Af => {
            " die 'n en is nie van het in te om wat vir met dat hy sy ek ons jy julle hulle op was as aan by maar ook kan sal moet word deur uit tot nog hierdie daardie so baie haar hom my jou waar wie hoe want omdat geen wees gaan kom gister môre vandag goed groot klein nuwe mooi dag tyd jaar huis altyd nooit nou hier daar "
        }
        Lang::Pl => {
            " i w nie na się z do to że jest jak o co ale po tak za od czy tym ten ta te są był była było być przez dla przy oraz jego jej ich mnie mi ja ty on ona my wy oni może tylko już jeszcze który która które kiedy gdzie bardzo też aby żeby lub ze we dzisiaj wczoraj jutro wszystko wszyscy można trzeba będzie mój moja moje twój nasz wasz dom dzieci czas rok dzień tutaj tam teraz zawsze nigdy "
        }
        Lang::Tr => {
            " ve bir bu da de için ile çok ne o mi mı mu mü ama gibi daha var yok ben sen biz siz onlar her en kadar sonra olarak olan değil ki ya şey bana sana ona şu diye veya ise nasıl neden çünkü zaman bugün yarın dün gün ev güzel büyük küçük yeni eski iyi kötü herkes şimdi burada orada önce biraz hep hiç oldu olur etti geldi gitti yaptı dedi biliyor istiyor "
        }
        Lang::Ru => {
            " и в не на что с он как а то это по но из к у за от так же для она они мы вы я ты был была было были быть его её их мне мой о бы только уже ещё если или когда где кто чтобы все всё при до "
        }
        _ => "",
    }
}

/// Latin languages that are not checked but look like one that is.
const OTHERS: [&str; 6] = [
    " och att det som en på är av för med till den har de inte om ett han men var jag hon sig så från vi du kan när efter där ut alla ",
    " og i det at en den til er som på de med han av ikke der var meg jeg et har for hun fra vi du kan når skal vil sig hvor ",
    " ja on ei se että oli hän mutta ovat kun niin tai myös jos kuin sen ole mitä joka minä sinä ",
    " a je v na se že to s z do o jako ale za po by jsem které byl jsou nebo jeho ako sa bol som ",
    " și de la în a nu cu pe o din că este un mai se care pentru sunt fi au am ce dar ",
    " a az és hogy nem is egy ez meg volt csak már van de mint ha el még azt ki vagy ",
];

fn hits(list: &str, word: &str) -> bool {
    // The lists have a space on both sides of each word.
    list.match_indices(word).any(|(i, _)| {
        list.as_bytes()[i.max(1) - 1] == b' ' && list.as_bytes().get(i + word.len()) == Some(&b' ')
    })
}

pub fn is_small_word(lang: Lang, low: &str) -> bool {
    !low.is_empty() && hits(small_words(lang), low)
}

/// The language of a text, if it is one of ours and it can be told. `hint` is the language of the
/// text around it, which decides when there are only a few words.
pub fn detect(text: &str, hint: Option<Lang>) -> Option<Lang> {
    let (mut latin, mut cyrillic, mut arabic, mut han, mut kana, mut hangul) = (0, 0, 0, 0, 0, 0);
    let mut indic = [0; 4];
    let (mut urdu, mut persian, mut foreign) = (0, 0, 0);
    for c in text.chars().take(4000) {
        match c {
            'a'..='z' | 'A'..='Z' | '\u{c0}'..='\u{24f}' => latin += 1,
            '\u{400}'..='\u{4ff}' => {
                cyrillic += 1;
                foreign += i32::from("іїєґўјљњћђџІЇЄҐЎЈ".contains(c));
            }
            '\u{600}'..='\u{6ff}' => {
                arabic += 1;
                urdu += i32::from("ٹڈڑںےہھ".contains(c));
                persian += i32::from("پچژگیک".contains(c));
            }
            '\u{900}'..='\u{97f}' => indic[0] += 1,
            '\u{a00}'..='\u{a7f}' => indic[1] += 1,
            '\u{b80}'..='\u{bff}' => indic[2] += 1,
            '\u{c00}'..='\u{c7f}' => indic[3] += 1,
            '\u{3040}'..='\u{30ff}' => kana += 1,
            '\u{4e00}'..='\u{9fff}' | '\u{3400}'..='\u{4dbf}' => han += 1,
            '\u{ac00}'..='\u{d7a3}' => hangul += 1,
            _ => {}
        }
    }
    // A sign of these scripts says about as much as three Latin letters.
    let scripts = [
        (latin, None),
        (cyrillic, (foreign == 0).then_some(Lang::Ru)),
        (
            arabic,
            if urdu > 0 {
                Some(Lang::Ur)
            } else {
                (persian == 0).then_some(Lang::Ar)
            },
        ),
        (
            3 * (han + kana),
            Some(if kana * 12 > han { Lang::Ja } else { Lang::Zh }),
        ),
        (3 * hangul, Some(Lang::Ko)),
        (indic[0], Some(Lang::Hi)),
        (indic[1], Some(Lang::Pa)),
        (indic[2], Some(Lang::Ta)),
        (indic[3], Some(Lang::Te)),
    ];
    let (most, lang) = scripts.into_iter().max_by_key(|s| s.0)?;
    if most == 0 {
        return None;
    }
    if latin < most {
        // Only the letters tell Persian and Ukrainian apart, so a short text follows its surroundings.
        return lang.or(hint.filter(|h| *h == Lang::Ur && arabic == most));
    }
    detect_latin(text, hint)
}

fn detect_latin(text: &str, hint: Option<Lang>) -> Option<Lang> {
    const LATIN: [Lang; 10] = [
        Lang::En,
        Lang::De,
        Lang::Fr,
        Lang::Es,
        Lang::It,
        Lang::Pt,
        Lang::Nl,
        Lang::Af,
        Lang::Pl,
        Lang::Tr,
    ];
    let mut score = [0u32; LATIN.len() + OTHERS.len()];
    let mut words = 0;
    let mut low = String::new();
    // Sentence-level Spanish inverted punctuation.
    if text.contains(['¿', '¡']) {
        score[3] += 2;
    }
    for word in text
        .split(|c: char| !(c.is_alphanumeric() || matches!(c, '\'' | '\u{2019}')))
        .filter(|w| !w.is_empty())
        .take(400)
    {
        words += 1;
        // Distinctive characters before lowercasing (Turkish dotted İ).
        if word.contains(['ğ', 'ı', 'İ', 'ş', 'Ğ', 'Ş']) {
            score[9] += 2;
        }
        low.clear();
        low.extend(
            word.chars()
                .flat_map(char::to_lowercase)
                .map(|c| if c == '\u{2019}' { '\'' } else { c }),
        );
        if low.contains(['ł', 'ą', 'ę', 'ś', 'ć', 'ź', 'ż', 'ń']) {
            score[8] += 2;
        }
        if low.contains('ñ') {
            score[3] += 2;
        }
        if low.contains(['ã', 'õ']) {
            score[5] += 2;
        }
        if low.contains('ß') {
            score[1] += 3;
        }
        if low == "'n" {
            score[7] += 3;
        }
        // Distinctive letters of non-supported Latin languages (Czech/Slovak, Nordic, Romanian, Hungarian).
        if low.contains([
            'ř', 'ě', 'ů', 'č', 'š', 'ž', 'å', 'æ', 'ø', 'ă', 'ș', 'ț', 'ő', 'ű',
        ]) {
            score[LATIN.len()] += 2;
        }
        // "l'homme" and "don't" count by their short half.
        let parts: [&str; 2] = match low.find('\'') {
            Some(0) | None => [&low, ""],
            Some(i) if low[i + 1..].len() <= 2 => [&low[..i], &low[i..]],
            Some(i) => [&low[..=i], ""],
        };
        for part in parts.into_iter().filter(|p| !p.is_empty()) {
            for (i, l) in LATIN.iter().enumerate() {
                score[i] += u32::from(hits(small_words(*l), part));
            }
            for (i, l) in OTHERS.iter().enumerate() {
                score[LATIN.len() + i] += u32::from(hits(l, part));
            }
        }
    }
    let best = score.iter().copied().max()?;
    let place = |l: Lang| LATIN.iter().position(|x| *x == l);
    // The language around it wins when nothing speaks clearly against it.
    if let Some(i) = hint.and_then(place)
        && (best <= 1 || score[i] * 3 >= best * 2)
        && (score[i] > 0 || words <= 6)
    {
        return hint;
    }
    let first = score.iter().position(|&s| s == best)?;
    let second = score
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != first)
        .map(|s| *s.1)
        .max()
        .unwrap_or(0);
    let clear = best >= 2 && best > second && best * 6 >= words;
    LATIN.get(first).copied().filter(|_| clear)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_are_told_apart() {
        for (text, lang) in [
            ("The dog is in the garden.", Lang::En),
            ("Der Hund ist im Garten.", Lang::De),
            ("Le chien est dans le jardin.", Lang::Fr),
            ("El perro está en el jardín.", Lang::Es),
            ("Il cane è nel giardino con la palla.", Lang::It),
            ("O cão está no jardim e não quer sair.", Lang::Pt),
            ("De hond is niet in het huis.", Lang::Nl),
            (
                "Die hond is nie in die huis nie, want hy speel met 'n bal.",
                Lang::Af,
            ),
            ("Pies jest w ogrodzie i nie chce wyjść.", Lang::Pl),
            ("Köpek bahçede ve çok mutlu bir hayvan.", Lang::Tr),
            ("Собака в саду.", Lang::Ru),
            ("الكلب في الحديقة", Lang::Ar),
            ("کتا باغ میں ہے", Lang::Ur),
            ("कुत्ता बगीचे में है", Lang::Hi),
            ("ਕੁੱਤਾ ਬਾਗ ਵਿੱਚ ਹੈ", Lang::Pa),
            ("நாய் தோட்டத்தில் உள்ளது", Lang::Ta),
            ("కుక్క తోటలో ఉంది", Lang::Te),
            ("犬は庭にいます", Lang::Ja),
            ("狗在花园里", Lang::Zh),
            ("개가 정원에 있다", Lang::Ko),
        ] {
            assert_eq!(detect(text, None), Some(lang), "{text}");
        }
        assert_eq!(detect("Hunden är i trädgården och det är bra.", None), None);
        assert_eq!(detect("Собака у саду і їсть.", None), None);
        assert_eq!(detect("Titel", None), None);
        assert_eq!(detect("Titel", Some(Lang::De)), Some(Lang::De));
        assert_eq!(
            detect("The dog is in the garden.", Some(Lang::De)),
            Some(Lang::En)
        );
        assert_eq!(detect("123 + 4", None), None);
    }

    #[test]
    fn short_sentences_and_distinctive_diacritics_detect_correctly() {
        for (text, lang) in [
            ("Bugün güneş çok güzel.", Lang::Tr),
            ("Żółć płynie powoli.", Lang::Pl),
            ("¿Dónde está el baño?", Lang::Es),
            ("Não sei se estão lá.", Lang::Pt),
            ("Große Straße in Berlin.", Lang::De),
            ("Dit is 'n goeie dag.", Lang::Af),
        ] {
            assert_eq!(detect(text, None), Some(lang), "{text}");
        }
        // Unsupported Latin and Cyrillic languages stay undetected.
        for other in [
            "Příliš žluťoučký kůň úpěl ďábelské ódy.",
            "Aceasta este o propoziție foarte scurtă și clară.",
            "Ez egy nagyon szép és rövid mondat őszintén.",
            "Det är en mycket bra dag för att gå ut.",
            "Вона читає цікаву книжку в бібліотеці і їсть.",
        ] {
            assert_eq!(detect(other, None), None, "{other}");
        }
    }
}
