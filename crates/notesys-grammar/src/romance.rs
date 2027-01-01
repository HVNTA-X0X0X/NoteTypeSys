//! General morphological agreement and context-diacritic checks for French, Spanish,
//! Italian, and Portuguese, validated against each language's packed dictionary (`spell::knows`).

use crate::Lang;
use crate::checks::hit;
use crate::lexicon::upper_first;
use crate::pack::{Hit, Sentence};
use crate::spell::knows;
use crate::token::class::*;

fn cased(s: &Sentence<'_>, i: usize, repl: String) -> String {
    if s.has(i, CAP) {
        upper_first(&repl)
    } else {
        repl
    }
}

pub fn check(lang: Lang, s: &Sentence<'_>, out: &mut Vec<Hit>) {
    match lang {
        Lang::Fr => french(s, out),
        Lang::Es => spanish(s, out),
        Lang::It => italian(s, out),
        Lang::Pt => portuguese(s, out),
        _ => {}
    }
}

// ---- French ----

fn french(s: &Sentence<'_>, out: &mut Vec<Hit>) {
    let n = s.list.len();
    for i in 0..n {
        let w = s.low(i);
        // Context diacritic: "ne sais pas ou", "là ou", "d'ou".
        if w == "ou" && i >= 1 {
            let prev = s.low(i - 1);
            let neg_know = i >= 2
                && prev == "pas"
                && matches!(
                    s.low(i - 2),
                    "sais" | "sait" | "savons" | "savez" | "savent"
                );
            let loc_cue = matches!(
                prev,
                "là" | "la" | "endroits" | "endroit" | "lieu" | "pays" | "ville" | "moment"
            );
            let after_sub = s.list.get(i + 1).is_some_and(|t| {
                t.is(WORD)
                    && matches!(
                        s.low(i + 1),
                        "il" | "elle" | "ils" | "elles" | "je" | "tu" | "nous" | "vous" | "on"
                    )
            });
            if neg_know || (loc_cue && after_sub) {
                hit(
                    out,
                    "fr.diacritic",
                    s.list[i].range(),
                    [cased(s, i, "où".into())],
                );
            }
        }
        if matches!(w, "d'ou" | "d’ou") {
            let q = if w.contains('’') {
                "d’où"
            } else {
                "d'où"
            };
            hit(
                out,
                "fr.diacritic",
                s.list[i].range(),
                [cased(s, i, q.into())],
            );
        }

        // Subject pronoun + verb agreement.
        if i + 1 < n && s.has(i + 1, WORD) && !s.has(i + 1, ODD | TIGHT) {
            let v = s.low(i + 1);
            if w == "nous" && v == "somme" {
                hit(
                    out,
                    "fr.agreement",
                    s.list[i + 1].range(),
                    [cased(s, i + 1, "sommes".into())],
                );
            } else if w == "vous" && v == "ete" {
                hit(
                    out,
                    "fr.agreement",
                    s.list[i + 1].range(),
                    [cased(s, i + 1, "êtes".into())],
                );
            } else if matches!(w, "ils" | "elles") && v == "est" {
                hit(
                    out,
                    "fr.agreement",
                    s.list[i + 1].range(),
                    [cased(s, i + 1, "sont".into())],
                );
            } else if w == "nous" && v == "ont" {
                hit(
                    out,
                    "fr.agreement",
                    s.list[i + 1].range(),
                    [cased(s, i + 1, "avons".into())],
                );
            } else if matches!(w, "ils" | "elles") && v == "a" {
                hit(
                    out,
                    "fr.agreement",
                    s.list[i + 1].range(),
                    [cased(s, i + 1, "ont".into())],
                );
            } else if matches!(w, "ils" | "elles")
                && v.len() >= 4
                && v.ends_with('e')
                && !matches!(v, "se" | "ne" | "me" | "te" | "le" | "de" | "que" | "elle")
            {
                let pl = format!("{v}nt");
                if knows(Lang::Fr, &pl) {
                    hit(
                        out,
                        "fr.agreement",
                        s.list[i + 1].range(),
                        [cased(s, i + 1, pl)],
                    );
                }
            }
        }

        // Plural determiner/numeral + noun (+ optional verb).
        if matches!(
            w,
            "les"
                | "des"
                | "ces"
                | "mes"
                | "tes"
                | "ses"
                | "nos"
                | "vos"
                | "leurs"
                | "deux"
                | "trois"
                | "quatre"
                | "cinq"
                | "six"
                | "sept"
                | "huit"
                | "neuf"
                | "dix"
                | "plusieurs"
        ) && i + 1 < n
            && s.has(i + 1, WORD)
            && !s.has(i + 1, CAP | ODD | TIGHT)
        {
            let noun = s.low(i + 1);
            let is_det = matches!(
                w,
                "les" | "des" | "ces" | "mes" | "tes" | "ses" | "nos" | "vos" | "leurs"
            );
            // Check plural noun + 3sg verb: "Les enfants joue dans..."
            if (noun.ends_with('s') || noun.ends_with('x'))
                && i + 2 < n
                && s.has(i + 2, WORD)
                && !s.has(i + 2, CAP | ODD)
            {
                let v = s.low(i + 2);
                if v.len() >= 4
                    && v.ends_with('e')
                    && !matches!(v, "que" | "qui" | "ne" | "se" | "de" | "le" | "la" | "elle" | "une" | "comme" | "pour" | "dans" | "avec" | "sans" | "entre" | "contre" | "sous" | "meme" | "même" | "encore" | "juste" | "reste" | "chose" | "force" | "suite" | "bonne" | "petite" | "grande" | "belle" | "jeune" | "autre" | "rouge" | "jaune" | "verte" | "noire" | "blanche" | "bleue" | "neuve" | "vieille" | "longue" | "seule" | "toute" | "libre" | "calme" | "propre" | "riche" | "pauvre" | "triste" | "drôle" | "faible" | "grave" | "simple" | "rapide" | "facile" | "utile" | "vide" | "large")
                    // Only fire when the plural verb form is known AND the word isn't an adjective agreeing with a following word.
                    && !s.low(i + 2).ends_with("able")
                    && !s.low(i + 2).ends_with("ible")
                    && !s.low(i + 2).ends_with("ique")
                    && !s.low(i + 2).ends_with("aire")
                    && !s.low(i + 2).ends_with("oire")
                    && !s.low(i + 2).ends_with("isme")
                    && !s.low(i + 2).ends_with("iste")
                {
                    let pl_v = format!("{v}nt");
                    // Guard against noun-modifier phrases like "des voitures neuve" or "des enfants sage" —
                    // require a subject-like determiner ("les/ces/mes/tes/ses/nos/vos/leurs") or known finite verb.
                    if (is_det && w != "des")
                        && knows(Lang::Fr, &pl_v)
                        && !matches!(
                            v,
                            "partie"
                                | "place"
                                | "forme"
                                | "classe"
                                | "liste"
                                | "table"
                                | "page"
                                | "ligne"
                                | "cause"
                                | "terre"
                                | "ville"
                                | "porte"
                                | "route"
                                | "carte"
                                | "lettre"
                                | "femme"
                                | "homme"
                                | "monde"
                                | "groupe"
                                | "centre"
                                | "mère"
                                | "père"
                                | "frère"
                                | "famille"
                                | "école"
                                | "maison"
                                | "chambre"
                                | "fenêtre"
                                | "voiture"
                                | "musique"
                                | "langue"
                                | "image"
                                | "scène"
                                | "histoire"
                                | "question"
                                | "réponse"
                                | "heure"
                                | "minute"
                                | "seconde"
                                | "semaine"
                                | "année"
                                | "période"
                                | "chose"
                                | "mesure"
                                | "nature"
                                | "culture"
                                | "lecture"
                                | "écriture"
                                | "peinture"
                                | "science"
                                | "méthode"
                                | "règle"
                                | "zone"
                                | "base"
                                | "note"
                                | "mode"
                                | "code"
                                | "site"
                                | "type"
                                | "rôle"
                                | "titre"
                                | "livre"
                                | "verre"
                        )
                    {
                        hit(
                            out,
                            "fr.agreement",
                            s.list[i + 2].range(),
                            [cased(s, i + 2, pl_v)],
                        );
                    }
                }
            }
            // Check plural determiner/numeral + singular noun: "des voiture neuves", "deux livre".
            if !noun.ends_with(['s', 'x', 'z'])
                && noun.len() >= 4
                && !matches!(noun, "plus" | "bien" | "tout" | "trop" | "très" | "sans" | "avec" | "pour" | "dans" | "leur" | "autre" | "même" | "petit" | "grand" | "bon" | "beau" | "vieux" | "nouveau" | "jeune" | "cher" | "vrai" | "faux" | "seul" | "premier" | "dernier" | "chaque" | "cent" | "mille" | "million" | "milliard" | "demi" | "fois" | "temps" | "corps" | "pays" | "bois" | "mois" | "cours" | "fils" | "sens" | "gens" | "prix" | "voix" | "choix" | "croix" | "paix" | "nez" | "gaz" | "riz" | "pas" | "cas" | "bas" | "bras" | "dos" | "os" | "poids" | "souris" | "brebis" | "tapis" | "avis" | "bruit" | "quoi" | "rien" | "qui" | "que" | "dont" | "où" | "et" | "ou" | "ni" | "ne" | "se" | "me" | "te" | "le" | "la" | "en" | "y" | "on" | "il" | "elle" | "nous" | "vous" | "ils" | "elles" | "ont" | "sont" | "est" | "fait" | "peut" | "veut" | "doit" | "faut" | "vont" | "aura" | "sera" | "avait" | "était" | "comme" | "encore" | "toujours" | "jamais" | "déjà" | "alors" | "donc" | "mais" | "car" | "moins" | "peu" | "beaucoup" | "assez" | "aussi")
                && !noun.ends_with("er")
                && !noun.ends_with("ir")
                && !noun.ends_with("ant")
                && !noun.ends_with("ent")
                && !noun.ends_with("té")
                && !noun.ends_with("ment")
                && !noun.ends_with("tion")
                // Skip if preceded by preposition+pronoun ambiguity ("pour les faire", "de les voir").
                && !(i >= 1 && matches!(s.low(i - 1), "de" | "pour" | "sans" | "avant" | "après" | "va" | "vais" | "vont" | "peut" | "peuvent" | "doit" | "doivent" | "veut" | "veulent" | "faut" | "aller" | "je" | "tu" | "il" | "elle" | "on" | "nous" | "vous" | "ils" | "elles" | "ne" | "se" | "me" | "te"))
                && !matches!(w, "les" | "mes" | "tes" | "ses" | "nos" | "vos" | "leurs")
            {
                let pl = format!("{noun}s");
                if knows(Lang::Fr, &pl)
                    // Require a clear nominal context: "des voiture neuves" or numeral + noun at end/before verb/prep.
                    && (w == "des" && s.list.get(i + 2).is_some_and(|t| t.is(WORD) && s.low(i + 2).ends_with('s') && s.low(i + 2).len() >= 4)
                        || !is_det && s.list.get(i + 2).is_none_or(|t| t.is(PUNCT) || matches!(s.low(i + 2), "et" | "ou" | "de" | "du" | "des" | "à" | "en" | "dans" | "sur" | "pour" | "avec" | "sans" | "qui" | "que")))
                {
                    hit(
                        out,
                        "fr.agreement",
                        s.list[i + 1].range(),
                        [cased(s, i + 1, pl)],
                    );
                }
            }
        }

        // French avoir + unagreed past participle: "elle a achetée du pain" -> "acheté".
        if matches!(w, "a" | "ai" | "as" | "avons" | "avez" | "ont")
            && i >= 1
            && matches!(
                s.low(i - 1),
                "je" | "j'" | "tu" | "il" | "elle" | "on" | "nous" | "vous" | "ils" | "elles"
            )
            && i + 1 < n
            && s.has(i + 1, WORD)
            && !s.has(i + 1, CAP | ODD | TIGHT)
        {
            // No agreement when there is no preceding direct object pronoun (l', la, les, que, qu').
            let prev2 = if i >= 2 { s.low(i - 2) } else { "" };
            let has_clitic = matches!(
                prev2,
                "l'" | "la" | "les" | "que" | "qu'" | "l’" | "qu’" | "m'" | "t'" | "nous" | "vous"
            );
            let pp = s.low(i + 1);
            if !has_clitic && pp.len() >= 5 {
                let base = pp
                    .strip_suffix("ées")
                    .or_else(|| pp.strip_suffix("ée"))
                    .or_else(|| pp.strip_suffix("és"));
                if let Some(stem) = base {
                    let masc = format!("{stem}é");
                    if knows(Lang::Fr, &masc) {
                        hit(
                            out,
                            "fr.participle",
                            s.list[i + 1].range(),
                            [cased(s, i + 1, masc)],
                        );
                    }
                }
            }
        }
    }
}

// ---- Spanish ----

fn es_has_pre_cue(s: &Sentence<'_>, start: usize) -> bool {
    (0..start).any(|i| matches!(s.low(i), "ayer" | "anoche" | "anteayer"))
}

fn es_has_post_cue(s: &Sentence<'_>, start: usize) -> bool {
    (start..s.list.len()).any(|i| matches!(s.low(i), "ayer" | "anoche" | "anteayer"))
}

fn spanish(s: &Sentence<'_>, out: &mut Vec<Hit>) {
    let n = s.list.len();
    for i in 0..n {
        let w = s.low(i);
        // Interrogative accents after "¿" or "no sé".
        if w == "¿" && i + 1 < n && s.has(i + 1, WORD) {
            let acc = match s.low(i + 1) {
                "donde" => Some("dónde"),
                "que" => Some("qué"),
                "como" => Some("cómo"),
                "cuando" => Some("cuándo"),
                "quien" => Some("quién"),
                "quienes" => Some("quiénes"),
                "cual" => Some("cuál"),
                "cuales" => Some("cuáles"),
                "cuanto" => Some("cuánto"),
                "cuantos" => Some("cuántos"),
                "cuanta" => Some("cuánta"),
                "cuantas" => Some("cuántas"),
                _ => None,
            };
            if let Some(repl) = acc {
                hit(
                    out,
                    "es.diacritic",
                    s.list[i + 1].range(),
                    [cased(s, i + 1, repl.into())],
                );
            }
        }
        if w == "sé" && i >= 1 && s.low(i - 1) == "no" && i + 1 < n {
            let acc = match s.low(i + 1) {
                "donde" => Some("dónde"),
                "como" => Some("cómo"),
                "cuando" => Some("cuándo"),
                "quien" => Some("quién"),
                "cual" => Some("cuál"),
                _ => None,
            };
            if let Some(repl) = acc {
                hit(
                    out,
                    "es.diacritic",
                    s.list[i + 1].range(),
                    [cased(s, i + 1, repl.into())],
                );
            }
        }

        // Subject pronoun + verb agreement (including irregular ser/ir/estar/tener/haber).
        if i + 1 < n && s.has(i + 1, WORD) && !s.has(i + 1, ODD | TIGHT) {
            let v = s.low(i + 1);
            let fix = match (w, v) {
                ("nosotros" | "nosotras", "fue" | "fui" | "fueron") => Some("fuimos"),
                ("nosotros" | "nosotras", "es" | "son" | "soy") => Some("somos"),
                ("nosotros" | "nosotras", "está" | "están" | "estoy") => Some("estamos"),
                ("nosotros" | "nosotras", "tiene" | "tienen" | "tengo") => Some("tenemos"),
                ("nosotros" | "nosotras", "hace" | "hacen" | "hago") => Some("hacemos"),
                ("nosotros" | "nosotras", "va" | "van" | "voy") => Some("vamos"),
                ("ellos" | "ellas", "fue" | "fui" | "fuimos") => Some("fueron"),
                ("ellos" | "ellas", "es" | "soy" | "somos") => Some("son"),
                ("ellos" | "ellas", "está" | "estoy" | "estamos") => Some("están"),
                ("ellos" | "ellas", "tiene" | "tengo" | "tenemos") => Some("tienen"),
                ("yo", "es" | "son" | "somos") => Some("soy"),
                ("yo", "está" | "están" | "estamos") => Some("estoy"),
                ("yo", "tiene" | "tienen" | "tenemos") => Some("tengo"),
                ("él" | "ella", "fuimos" | "fueron" | "fui") => Some("fue"),
                ("él" | "ella", "somos" | "son" | "soy") => Some("es"),
                _ => None,
            };
            if let Some(repl) = fix {
                hit(
                    out,
                    "es.agreement",
                    s.list[i + 1].range(),
                    [cased(s, i + 1, repl.into())],
                );
            }
        }

        // 3sg preterite accent with ayer/anoche/anteayer: "El tren llego ayer..." -> "llegó".
        if matches!(
            w,
            "el" | "la" | "un" | "una" | "este" | "esta" | "ese" | "esa" | "mi" | "su"
        ) && i + 2 < n
            && s.has(i + 1, WORD)
            && !s.has(i + 1, CAP | ODD)
            && s.has(i + 2, WORD)
            && !s.has(i + 2, CAP | ODD)
        {
            let v = s.low(i + 2);
            if v.len() >= 4
                && v.ends_with('o')
                && !matches!(
                    v,
                    "no" | "lo"
                        | "como"
                        | "pero"
                        | "solo"
                        | "poco"
                        | "mucho"
                        | "todo"
                        | "otro"
                        | "mismo"
                        | "tampoco"
                        | "tanto"
                        | "bajo"
                        | "alto"
                        | "nuevo"
                        | "viejo"
                        | "malo"
                        | "bueno"
                        | "claro"
                        | "justo"
                        | "luego"
                        | "pronto"
                        | "dentro"
                        | "fuero"
                )
                && (es_has_post_cue(s, i + 3) || es_has_pre_cue(s, i))
            {
                let pret = format!("{}ó", &v[..v.len() - 1]);
                // Confirm it is a valid preterite form in the lexicon (and not a noun/adj ending in -o).
                if knows(Lang::Es, &pret) && !s.low(i + 1).ends_with("s") {
                    // Ensure verb-like context (not "la casa bonito ayer", which has copula/no ayer right after).
                    let next = s.low(i + 3);
                    if matches!(next, "ayer" | "anoche" | "anteayer") {
                        hit(
                            out,
                            "es.diacritic",
                            s.list[i + 2].range(),
                            [cased(s, i + 2, pret)],
                        );
                    }
                }
            }
        }

        // Plural NP + 3sg verb: "Los niños juega en el jardín." -> "juegan".
        if matches!(
            w,
            "los"
                | "las"
                | "unos"
                | "unas"
                | "estos"
                | "estas"
                | "esos"
                | "esas"
                | "mis"
                | "tus"
                | "sus"
                | "nuestros"
                | "nuestras"
        ) && i + 2 < n
            && s.has(i + 1, WORD)
            && !s.has(i + 1, CAP | ODD)
            && s.low(i + 1).ends_with('s')
            && s.has(i + 2, WORD)
            && !s.has(i + 2, CAP | ODD)
        {
            let v = s.low(i + 2);
            if v.len() >= 4
                && (v.ends_with('a') || v.ends_with('e'))
                && !matches!(
                    v,
                    "que"
                        | "para"
                        | "con"
                        | "sin"
                        | "como"
                        | "pero"
                        | "porque"
                        | "entre"
                        | "sobre"
                        | "hacia"
                        | "hasta"
                        | "desde"
                        | "durante"
                        | "donde"
                        | "cuando"
                        | "esta"
                        | "este"
                        | "toda"
                        | "otra"
                        | "misma"
                        | "nueva"
                        | "vieja"
                        | "buena"
                        | "mala"
                        | "grande"
                        | "verde"
                        | "roja"
                        | "blanca"
                        | "negra"
                        | "bonita"
                        | "pequeña"
                        | "alta"
                        | "baja"
                        | "larga"
                        | "corta"
                        | "clara"
                        | "lista"
                        | "sola"
                        | "junta"
                        | "llena"
                        | "seca"
                        | "dura"
                        | "pura"
                        | "rara"
                        | "cara"
                        | "fuerte"
                        | "dulce"
                        | "triste"
                        | "pobre"
                        | "libre"
                        | "breve"
                        | "grave"
                        | "suave"
                        | "doble"
                        | "triple"
                        | "simple"
                        | "posible"
                        | "imposible"
                        | "amable"
                        | "enorme"
                        | "alegre"
                        | "humilde"
                        | "caliente"
                        | "reciente"
                        | "diferente"
                        | "siguiente"
                        | "presente"
                        | "excelente"
                        | "importante"
                        | "interesante"
                        | "elegante"
                        | "brillante"
                        | "bastante"
                )
                && !v.ends_with("ita")
                && !v.ends_with("osa")
                && !v.ends_with("ada")
                && !v.ends_with("ida")
                && !v.ends_with("ura")
                && !v.ends_with("ora")
                && !v.ends_with("era")
                && !v.ends_with("nte")
                && !v.ends_with("ble")
            {
                let pl_v = format!("{v}n");
                if knows(Lang::Es, &pl_v) {
                    hit(
                        out,
                        "es.agreement",
                        s.list[i + 2].range(),
                        [cased(s, i + 2, pl_v)],
                    );
                }
            }
        }

        // Gender predicate adjective agreement: "La casa es muy bonito." -> "bonita".
        if matches!(
            w,
            "la" | "una" | "esta" | "esa" | "mi" | "su" | "el" | "un" | "este" | "ese"
        ) && i + 3 < n
            && s.has(i + 1, WORD)
            && !s.has(i + 1, CAP | ODD)
            && matches!(s.low(i + 2), "es" | "está" | "estaba" | "era" | "parece")
        {
            let is_fem = matches!(w, "la" | "una" | "esta" | "esa")
                && s.low(i + 1).ends_with('a')
                && !matches!(
                    s.low(i + 1),
                    "día"
                        | "mapa"
                        | "problema"
                        | "tema"
                        | "sistema"
                        | "programa"
                        | "idioma"
                        | "poema"
                        | "drama"
                        | "clima"
                        | "planeta"
                        | "agua"
                        | "mano"
                        | "foto"
                        | "radio"
                        | "moto"
                );
            let is_masc = matches!(w, "el" | "un" | "este" | "ese")
                && s.low(i + 1).ends_with('o')
                && !matches!(s.low(i + 1), "mano" | "foto" | "radio" | "moto");
            if is_fem || is_masc {
                let adj_idx = if matches!(
                    s.low(i + 3),
                    "muy" | "bastante" | "tan" | "más" | "menos" | "algo" | "poco" | "demasiado"
                ) && i + 4 < n
                {
                    i + 4
                } else {
                    i + 3
                };
                if s.has(adj_idx, WORD) && !s.has(adj_idx, CAP | ODD) {
                    let adj = s.low(adj_idx);
                    if adj.len() >= 4 {
                        if is_fem
                            && adj.ends_with('o')
                            && !matches!(
                                adj,
                                "poco"
                                    | "mucho"
                                    | "todo"
                                    | "solo"
                                    | "otro"
                                    | "mismo"
                                    | "esto"
                                    | "eso"
                                    | "algo"
                                    | "pero"
                                    | "como"
                                    | "cuando"
                                    | "tampoco"
                                    | "tarde"
                                    | "cerca"
                                    | "lejos"
                                    | "dentro"
                                    | "fuera"
                                    | "junto"
                                    | "listo"
                                    | "cierto"
                            )
                            && s.list.get(adj_idx + 1).is_none_or(|t| {
                                t.is(PUNCT)
                                    || matches!(s.low(adj_idx + 1), "y" | "pero" | "o" | "porque")
                            })
                        {
                            let fem = format!("{}a", &adj[..adj.len() - 1]);
                            if knows(Lang::Es, &fem) {
                                hit(
                                    out,
                                    "es.agreement",
                                    s.list[adj_idx].range(),
                                    [cased(s, adj_idx, fem)],
                                );
                            }
                        } else if is_masc
                            && adj.ends_with('a')
                            && !matches!(
                                adj,
                                "nada"
                                    | "nunca"
                                    | "cerca"
                                    | "fuera"
                                    | "para"
                                    | "cada"
                                    | "esta"
                                    | "una"
                                    | "toda"
                                    | "otra"
                                    | "misma"
                                    | "poca"
                                    | "mucha"
                                    | "algo"
                                    | "ahora"
                                    | "todavía"
                            )
                            && s.list.get(adj_idx + 1).is_none_or(|t| {
                                t.is(PUNCT)
                                    || matches!(s.low(adj_idx + 1), "y" | "pero" | "o" | "porque")
                            })
                        {
                            let masc = format!("{}o", &adj[..adj.len() - 1]);
                            if knows(Lang::Es, &masc) {
                                hit(
                                    out,
                                    "es.agreement",
                                    s.list[adj_idx].range(),
                                    [cased(s, adj_idx, masc)],
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}

// ---- Italian ----

fn italian(s: &Sentence<'_>, out: &mut Vec<Hit>) {
    let n = s.list.len();
    for i in 0..n {
        let w = s.low(i);
        // Subject pronoun + common irregular/regular verbs.
        if i + 1 < n && s.has(i + 1, WORD) && !s.has(i + 1, ODD | TIGHT) {
            let v = s.low(i + 1);
            let fix = match (w, v) {
                ("noi", "è" | "sono" | "sei") => Some("siamo"),
                ("noi", "ha" | "hanno" | "ho" | "hai") => Some("abbiamo"),
                ("voi", "è" | "sono" | "siamo") => Some("siete"),
                ("voi", "ha" | "hanno" | "abbiamo") => Some("avete"),
                ("loro", "è" | "siamo" | "sei") => Some("sono"),
                ("loro", "ha" | "abbiamo" | "ho") => Some("hanno"),
                ("io", "sei" | "è" | "siamo" | "siete") => Some("sono"),
                ("io", "hai" | "ha" | "abbiamo" | "avete") => Some("ho"),
                _ => None,
            };
            if let Some(repl) = fix {
                hit(
                    out,
                    "it.agreement",
                    s.list[i + 1].range(),
                    [cased(s, i + 1, repl.into())],
                );
            }
        }

        // Plural determiner + plural noun + 3sg verb: "I bambini gioca in giardino." -> "giocano".
        if matches!(
            w,
            "i" | "gli" | "le" | "questi" | "queste" | "quei" | "quegli" | "quelle"
        ) && i + 2 < n
            && s.has(i + 1, WORD)
            && !s.has(i + 1, CAP | ODD)
            && s.has(i + 2, WORD)
            && !s.has(i + 2, CAP | ODD)
        {
            let noun = s.low(i + 1);
            let v = s.low(i + 2);
            let pl_noun = (matches!(w, "i" | "gli" | "questi" | "quei" | "quegli")
                && noun.ends_with('i'))
                || (matches!(w, "le" | "queste" | "quelle") && noun.ends_with('e'));
            if pl_noun && v.len() >= 4 {
                if v.ends_with('a')
                    && !matches!(
                        v,
                        "molto"
                            | "tanta"
                            | "tutta"
                            | "altra"
                            | "prima"
                            | "nuova"
                            | "buona"
                            | "bella"
                            | "casa"
                            | "sera"
                            | "cosa"
                            | "vita"
                            | "scuola"
                            | "storia"
                            | "porta"
                            | "città"
                            | "senza"
                            | "sopra"
                            | "sotto"
                            | "ancora"
                            | "allora"
                            | "quasi"
                            | "solo"
                            | "poca"
                            | "vera"
                            | "cara"
                            | "dura"
                            | "pura"
                            | "rossa"
                            | "nera"
                            | "bianca"
                            | "gialla"
                            | "piccola"
                            | "brava"
                            | "stanche"
                    )
                {
                    let pl_v = format!("{v}no");
                    if knows(Lang::It, &pl_v) {
                        hit(
                            out,
                            "it.agreement",
                            s.list[i + 2].range(),
                            [cased(s, i + 2, pl_v)],
                        );
                    }
                } else if v.ends_with('e')
                    && !matches!(
                        v,
                        "che"
                            | "come"
                            | "dove"
                            | "perché"
                            | "anche"
                            | "sempre"
                            | "mentre"
                            | "invece"
                            | "bene"
                            | "male"
                            | "forse"
                            | "quindi"
                            | "inoltre"
                            | "grande"
                            | "forte"
                            | "dolce"
                            | "triste"
                            | "breve"
                            | "grave"
                            | "felice"
                            | "facile"
                            | "utile"
                            | "simile"
                            | "verde"
                            | "gentile"
                            | "possibile"
                            | "buone"
                            | "belle"
                            | "nuove"
                            | "alte"
                            | "basse"
                            | "altre"
                            | "tutte"
                            | "molte"
                            | "poche"
                            | "tante"
                            | "stesse"
                            | "stanche"
                            | "rosse"
                            | "nere"
                            | "bianche"
                            | "gialle"
                            | "piccole"
                            | "brave"
                            | "vere"
                            | "care"
                            | "lunghe"
                            | "corte"
                            | "prime"
                            | "ultime"
                            | "giovani"
                            | "vecchie"
                            | "italiane"
                            | "francesi"
                            | "tedesche"
                            | "inglesi"
                    )
                {
                    let pl_v = format!("{}ono", &v[..v.len() - 1]);
                    if knows(Lang::It, &pl_v) {
                        hit(
                            out,
                            "it.agreement",
                            s.list[i + 2].range(),
                            [cased(s, i + 2, pl_v)],
                        );
                    }
                }
            }
        }

        // Plural feminine/masculine predicate adjective: "Queste ragazze sono stanco." -> "stanche".
        if matches!(
            w,
            "queste" | "quelle" | "le" | "questi" | "quelli" | "i" | "gli"
        ) && i + 3 < n
            && s.has(i + 1, WORD)
            && !s.has(i + 1, CAP | ODD)
            && s.low(i + 2) == "sono"
        {
            let adj_idx = if matches!(
                s.low(i + 3),
                "molto" | "così" | "troppo" | "poco" | "abbastanza"
            ) && i + 4 < n
            {
                i + 4
            } else {
                i + 3
            };
            if s.has(adj_idx, WORD) && !s.has(adj_idx, CAP | ODD) {
                let adj = s.low(adj_idx);
                let is_fp = matches!(w, "queste" | "quelle" | "le") && s.low(i + 1).ends_with('e');
                let is_mp =
                    matches!(w, "questi" | "quelli" | "i" | "gli") && s.low(i + 1).ends_with('i');
                if adj.len() >= 4
                    && s.list.get(adj_idx + 1).is_none_or(|t| {
                        t.is(PUNCT) || matches!(s.low(adj_idx + 1), "e" | "ma" | "o")
                    })
                {
                    if is_fp
                        && adj.ends_with(['o', 'a', 'i'])
                        && !matches!(
                            adj,
                            "molto"
                                | "poco"
                                | "troppo"
                                | "subito"
                                | "presto"
                                | "tardi"
                                | "tutto"
                                | "qui"
                                | "lì"
                                | "già"
                                | "mai"
                                | "poi"
                                | "ora"
                                | "casa"
                                | "scuola"
                                | "oggi"
                                | "ieri"
                                | "domani"
                                | "spesso"
                                | "tanto"
                                | "solo"
                                | "proprio"
                        )
                    {
                        let stem = &adj[..adj.len() - 1];
                        let repl = if stem.ends_with(['c', 'g']) {
                            format!("{stem}he")
                        } else {
                            format!("{stem}e")
                        };
                        if knows(Lang::It, &repl) {
                            hit(
                                out,
                                "it.agreement",
                                s.list[adj_idx].range(),
                                [cased(s, adj_idx, repl)],
                            );
                        }
                    } else if is_mp
                        && adj.ends_with(['o', 'a', 'e'])
                        && !matches!(
                            adj,
                            "molto"
                                | "poco"
                                | "troppo"
                                | "subito"
                                | "presto"
                                | "tardi"
                                | "tutto"
                                | "bene"
                                | "male"
                                | "sempre"
                                | "forse"
                                | "anche"
                                | "casa"
                                | "scuola"
                                | "oggi"
                                | "ieri"
                                | "domani"
                                | "spesso"
                                | "tanto"
                                | "solo"
                                | "proprio"
                                | "forte"
                                | "grande"
                                | "felice"
                                | "facile"
                                | "triste"
                                | "breve"
                                | "grave"
                        )
                    {
                        let stem = &adj[..adj.len() - 1];
                        let repl = if stem.ends_with(['c', 'g']) {
                            format!("{stem}hi")
                        } else {
                            format!("{stem}i")
                        };
                        if knows(Lang::It, &repl) {
                            hit(
                                out,
                                "it.agreement",
                                s.list[adj_idx].range(),
                                [cased(s, adj_idx, repl)],
                            );
                        }
                    }
                }
            }
        }

        // Numeral >= 2 + singular noun: "due amico" -> "due amici".
        if matches!(
            w,
            "due"
                | "tre"
                | "quattro"
                | "cinque"
                | "sei"
                | "sette"
                | "otto"
                | "nove"
                | "dieci"
                | "molti"
                | "molte"
                | "tanti"
                | "tante"
                | "diversi"
                | "diverse"
                | "alcuni"
                | "alcune"
        ) && i + 1 < n
            && s.has(i + 1, WORD)
            && !s.has(i + 1, CAP | ODD | TIGHT)
            && s.list.get(i + 2).is_none_or(|t| {
                t.is(PUNCT)
                    || matches!(
                        s.low(i + 2),
                        "e" | "o"
                            | "in"
                            | "di"
                            | "a"
                            | "da"
                            | "con"
                            | "per"
                            | "che"
                            | "ma"
                            | "nel"
                            | "nella"
                    )
            })
        {
            let noun = s.low(i + 1);
            if noun.len() >= 4
                && !matches!(
                    noun,
                    "anni"
                        | "mesi"
                        | "giorni"
                        | "volte"
                        | "persone"
                        | "euro"
                        | "cento"
                        | "mila"
                        | "tutto"
                        | "altro"
                        | "molto"
                        | "poco"
                        | "solo"
                        | "primo"
                        | "ultimo"
                        | "meno"
                        | "circa"
                        | "mezzo"
                        | "volta"
                        | "ora"
                        | "dopo"
                        | "prima"
                        | "senza"
                        | "contro"
                        | "sopra"
                        | "sotto"
                        | "verso"
                        | "entro"
                        | "fino"
                        | "oltre"
                        | "quasi"
                        | "basta"
                        | "ecco"
                        | "sono"
                        | "siamo"
                        | "siete"
                        | "hanno"
                        | "avete"
                        | "vanno"
                        | "fanno"
                        | "stanno"
                        | "danno"
                        | "era"
                        | "erano"
                        | "aveva"
                        | "avevano"
                        | "troppo"
                )
            {
                let stem = &noun[..noun.len() - 1];
                let repl = if noun.ends_with("ico") {
                    Some(format!("{stem}i"))
                } else if noun.ends_with("co") || noun.ends_with("go") {
                    let c = if noun.ends_with("co") { "chi" } else { "ghi" };
                    Some(format!("{}{c}", &noun[..noun.len() - 2]))
                } else if noun.ends_with('o') {
                    Some(format!("{stem}i"))
                } else if noun.ends_with("ca") || noun.ends_with("ga") {
                    let c = if noun.ends_with("ca") { "che" } else { "ghe" };
                    Some(format!("{}{c}", &noun[..noun.len() - 2]))
                } else if noun.ends_with('a') {
                    Some(format!("{stem}e"))
                } else {
                    None
                };
                if let Some(pl) = repl
                    && knows(Lang::It, &pl)
                {
                    hit(
                        out,
                        "it.agreement",
                        s.list[i + 1].range(),
                        [cased(s, i + 1, pl)],
                    );
                }
            }
        }
    }
}

// ---- Portuguese ----

fn portuguese(s: &Sentence<'_>, out: &mut Vec<Hit>) {
    let n = s.list.len();
    for i in 0..n {
        let w = s.low(i);
        // "de manha" -> "de manhã"
        if w == "manha"
            && i >= 1
            && matches!(
                s.low(i - 1),
                "de" | "pela" | "esta" | "nesta" | "toda" | "uma" | "a" | "da" | "na" | "boa"
            )
        {
            hit(
                out,
                "pt.diacritic",
                s.list[i].range(),
                [cased(s, i, "manhã".into())],
            );
        }

        // Subject pronoun + verb agreement.
        if i + 1 < n && s.has(i + 1, WORD) && !s.has(i + 1, ODD | TIGHT) {
            let v = s.low(i + 1);
            let fix = match (w, v) {
                ("nós", "foi" | "fui" | "foram") => Some("fomos"),
                ("nós", "é" | "sou" | "são") => Some("somos"),
                ("nós", "está" | "estou" | "estão") => Some("estamos"),
                ("nós", "tem" | "tenho" | "têm") => Some("temos"),
                ("nós", "vai" | "vou" | "vão") => Some("vamos"),
                ("eles" | "elas", "foi" | "fui" | "fomos") => Some("foram"),
                ("eles" | "elas", "é" | "sou" | "somos") => Some("são"),
                ("eles" | "elas", "está" | "estou" | "estamos") => Some("estão"),
                ("eu", "é" | "são" | "somos") => Some("sou"),
                ("eu", "foi" | "fomos" | "foram") => Some("fui"),
                ("eu", "está" | "estão" | "estamos") => Some("estou"),
                _ => None,
            };
            if let Some(repl) = fix {
                hit(
                    out,
                    "pt.agreement",
                    s.list[i + 1].range(),
                    [cased(s, i + 1, repl.into())],
                );
            }
        }

        // Plural determiner + plural noun + 3sg verb: "As crianças brinca no jardim." -> "brincam".
        if matches!(
            w,
            "os" | "as"
                | "uns"
                | "umas"
                | "estes"
                | "estas"
                | "esses"
                | "essas"
                | "meus"
                | "minhas"
                | "seus"
                | "suas"
                | "nossos"
                | "nossas"
        ) && i + 2 < n
            && s.has(i + 1, WORD)
            && !s.has(i + 1, CAP | ODD)
            && s.low(i + 1).ends_with('s')
            && s.has(i + 2, WORD)
            && !s.has(i + 2, CAP | ODD)
        {
            let v = s.low(i + 2);
            if v.len() >= 4
                && (v.ends_with('a') || v.ends_with('e'))
                && !matches!(
                    v,
                    "que"
                        | "para"
                        | "com"
                        | "sem"
                        | "como"
                        | "mas"
                        | "porque"
                        | "entre"
                        | "sobre"
                        | "onde"
                        | "quando"
                        | "esta"
                        | "este"
                        | "toda"
                        | "outra"
                        | "mesma"
                        | "nova"
                        | "velha"
                        | "boa"
                        | "grande"
                        | "verde"
                        | "branca"
                        | "preta"
                        | "bonita"
                        | "pequena"
                        | "alta"
                        | "baixa"
                        | "longa"
                        | "curta"
                        | "clara"
                        | "sola"
                        | "cheia"
                        | "seca"
                        | "dura"
                        | "pura"
                        | "rara"
                        | "cara"
                        | "forte"
                        | "doce"
                        | "triste"
                        | "pobre"
                        | "livre"
                        | "breve"
                        | "grave"
                        | "suave"
                        | "simples"
                        | "alegre"
                        | "enorme"
                        | "quente"
                        | "recente"
                        | "diferente"
                        | "seguinte"
                        | "presente"
                        | "excelente"
                        | "importante"
                        | "interessante"
                        | "elegante"
                        | "brilhante"
                        | "bastante"
                )
                && !v.ends_with("osa")
                && !v.ends_with("ada")
                && !v.ends_with("ida")
                && !v.ends_with("ura")
                && !v.ends_with("ora")
                && !v.ends_with("era")
                && !v.ends_with("nte")
                && !v.ends_with("vel")
            {
                let pl_v = format!("{v}m");
                if knows(Lang::Pt, &pl_v) {
                    hit(
                        out,
                        "pt.agreement",
                        s.list[i + 2].range(),
                        [cased(s, i + 2, pl_v)],
                    );
                }
            }
        }

        // Coordinated plural predicate adjective: "são bonitas e grande." -> "grandes".
        if matches!(w, "são" | "estão" | "eram" | "estavam" | "foram")
            && i + 3 < n
            && s.has(i + 1, WORD)
            && !s.has(i + 1, CAP | ODD)
            && s.low(i + 1).ends_with('s')
            && s.low(i + 2) == "e"
            && s.has(i + 3, WORD)
            && !s.has(i + 3, CAP | ODD)
            && s.list.get(i + 4).is_none_or(|t| t.is(PUNCT))
        {
            let adj = s.low(i + 3);
            if adj.len() >= 4 && adj.ends_with(['a', 'o', 'e']) {
                let pl = format!("{adj}s");
                if knows(Lang::Pt, &pl) {
                    hit(
                        out,
                        "pt.agreement",
                        s.list[i + 3].range(),
                        [cased(s, i + 3, pl)],
                    );
                }
            }
        }
    }
}
