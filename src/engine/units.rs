//! Units of measure and money: what they are called, and how to get from one to another.

use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Length,
    Mass,
    Temperature,
    Area,
    Volume,
    Time,
    Speed,
    Data,
    Energy,
    Power,
    Pressure,
    Force,
    Angle,
    Money,
}

impl Kind {
    pub const ALL: [Self; 14] = [
        Self::Length,
        Self::Mass,
        Self::Temperature,
        Self::Area,
        Self::Volume,
        Self::Time,
        Self::Speed,
        Self::Data,
        Self::Energy,
        Self::Power,
        Self::Pressure,
        Self::Force,
        Self::Angle,
        Self::Money,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Length => "Length",
            Self::Mass => "Weight",
            Self::Temperature => "Temperature",
            Self::Area => "Area",
            Self::Volume => "Volume",
            Self::Time => "Time",
            Self::Speed => "Speed",
            Self::Data => "Data",
            Self::Energy => "Energy",
            Self::Power => "Power",
            Self::Pressure => "Pressure",
            Self::Force => "Force",
            Self::Angle => "Angle",
            Self::Money => "Currency",
        }
    }
}

/// A unit: `value * factor + offset` is the value in the main unit of its kind.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Unit {
    pub kind: Kind,
    /// How it is written after a number.
    pub sign: &'static str,
    pub name: &'static str,
    /// Other ways to write it, in lower case, with spaces between them.
    also: &'static str,
    factor: f64,
    offset: f64,
}

const fn unit(
    kind: Kind,
    sign: &'static str,
    name: &'static str,
    also: &'static str,
    factor: f64,
) -> Unit {
    Unit {
        kind,
        sign,
        name,
        also,
        factor,
        offset: 0.0,
    }
}

use Kind as K;
pub static UNITS: &[Unit] = &[
    unit(
        K::Length,
        "mm",
        "Millimeters",
        "millimeter millimetre millimetres",
        1e-3,
    ),
    unit(
        K::Length,
        "cm",
        "Centimeters",
        "centimeter centimetre centimetres",
        1e-2,
    ),
    unit(K::Length, "m", "Meters", "meter metre metres", 1.0),
    unit(
        K::Length,
        "km",
        "Kilometers",
        "kilometer kilometre kilometres",
        1e3,
    ),
    unit(K::Length, "in", "Inches", "inch \"", 0.0254),
    unit(K::Length, "ft", "Feet", "foot", 0.3048),
    unit(K::Length, "yd", "Yards", "yard", 0.9144),
    unit(K::Length, "mi", "Miles", "mile", 1609.344),
    unit(K::Length, "nmi", "Nautical miles", "", 1852.0),
    unit(
        K::Length,
        "µm",
        "Micrometers",
        "um micrometer micron microns",
        1e-6,
    ),
    unit(K::Length, "nm", "Nanometers", "nanometer", 1e-9),
    unit(
        K::Length,
        "ly",
        "Light years",
        "lightyear lightyears",
        9.460_730_472_580_8e15,
    ),
    unit(K::Mass, "mg", "Milligrams", "milligram", 1e-6),
    unit(K::Mass, "g", "Grams", "gram", 1e-3),
    unit(K::Mass, "kg", "Kilograms", "kilogram kilo kilos", 1.0),
    unit(K::Mass, "t", "Tonnes", "tonne", 1e3),
    unit(K::Mass, "oz", "Ounces", "ounce", 0.028_349_523_125),
    unit(K::Mass, "lb", "Pounds", "lbs pound", 0.453_592_37),
    unit(K::Mass, "st", "Stones", "stone", 6.350_293_18),
    Unit {
        kind: K::Temperature,
        sign: "°C",
        name: "Celsius",
        also: "c degc",
        factor: 1.0,
        offset: 273.15,
    },
    Unit {
        kind: K::Temperature,
        sign: "°F",
        name: "Fahrenheit",
        also: "f degf",
        factor: 5.0 / 9.0,
        offset: 273.15 - 32.0 * 5.0 / 9.0,
    },
    unit(K::Temperature, "K", "Kelvin", "k", 1.0),
    unit(K::Area, "cm²", "Square centimeters", "cm2 cm^2 sqcm", 1e-4),
    unit(K::Area, "m²", "Square meters", "m2 m^2 sqm", 1.0),
    unit(K::Area, "ha", "Hectares", "hectare", 1e4),
    unit(K::Area, "km²", "Square kilometers", "km2 km^2 sqkm", 1e6),
    unit(K::Area, "ft²", "Square feet", "ft2 ft^2 sqft", 0.092_903_04),
    unit(K::Area, "ac", "Acres", "acre", 4_046.856_422_4),
    unit(
        K::Area,
        "mi²",
        "Square miles",
        "mi2 mi^2 sqmi",
        2_589_988.110_336,
    ),
    unit(
        K::Volume,
        "ml",
        "Milliliters",
        "milliliter millilitre millilitres",
        1e-6,
    ),
    unit(K::Volume, "l", "Liters", "liter litre litres", 1e-3),
    unit(K::Volume, "m³", "Cubic meters", "m3 m^3", 1.0),
    unit(K::Volume, "cm³", "Cubic centimeters", "cm3 cm^3", 1e-6),
    unit(
        K::Volume,
        "tsp",
        "Teaspoons (US)",
        "teaspoon teaspoons",
        4.928_921_593_75e-6,
    ),
    unit(
        K::Volume,
        "tbsp",
        "Tablespoons (US)",
        "tablespoon tablespoons",
        1.478_676_478_125e-5,
    ),
    unit(K::Volume, "cup", "Cups (US)", "cups", 2.365_882_365e-4),
    unit(K::Volume, "pt", "Pints (US)", "pint pints", 4.731_764_73e-4),
    unit(
        K::Volume,
        "gal",
        "Gallons (US)",
        "gallon gallons",
        3.785_411_784e-3,
    ),
    unit(K::Time, "ms", "Milliseconds", "millisecond", 1e-3),
    unit(K::Time, "s", "Seconds", "sec secs second", 1.0),
    unit(K::Time, "min", "Minutes", "mins minute", 60.0),
    unit(K::Time, "h", "Hours", "hr hrs hour", 3600.0),
    unit(K::Time, "d", "Days", "day", 86_400.0),
    unit(K::Time, "wk", "Weeks", "week", 604_800.0),
    unit(K::Time, "yr", "Years", "year", 31_557_600.0),
    unit(
        K::Speed,
        "km/h",
        "Kilometers per hour",
        "kmh kph",
        1.0 / 3.6,
    ),
    unit(K::Speed, "m/s", "Meters per second", "mps", 1.0),
    unit(K::Speed, "mph", "Miles per hour", "mi/h", 0.447_04),
    unit(K::Speed, "kn", "Knots", "knot", 1852.0 / 3600.0),
    unit(K::Data, "bit", "Bits", "", 0.125),
    unit(K::Data, "B", "Bytes", "byte", 1.0),
    unit(K::Data, "KB", "Kilobytes", "kilobyte", 1e3),
    unit(K::Data, "MB", "Megabytes", "megabyte", 1e6),
    unit(K::Data, "GB", "Gigabytes", "gigabyte", 1e9),
    unit(K::Data, "TB", "Terabytes", "terabyte", 1e12),
    unit(K::Data, "KiB", "Kibibytes", "kibibyte", 1024.0),
    unit(K::Data, "MiB", "Mebibytes", "mebibyte", 1_048_576.0),
    unit(K::Data, "GiB", "Gibibytes", "gibibyte", 1_073_741_824.0),
    unit(K::Energy, "J", "Joules", "joule", 1.0),
    unit(K::Energy, "kJ", "Kilojoules", "kilojoule", 1e3),
    unit(K::Energy, "cal", "Calories", "calorie", 4.184),
    unit(K::Energy, "kcal", "Kilocalories", "kilocalorie", 4184.0),
    unit(K::Energy, "Wh", "Watt hours", "", 3600.0),
    unit(K::Energy, "kWh", "Kilowatt hours", "", 3.6e6),
    unit(
        K::Energy,
        "eV",
        "Electronvolts",
        "electronvolt",
        1.602_176_634e-19,
    ),
    unit(K::Power, "W", "Watts", "watt", 1.0),
    unit(K::Power, "kW", "Kilowatts", "kilowatt", 1e3),
    unit(K::Power, "hp", "Horsepower", "", 745.699_871_582_270_2),
    unit(K::Pressure, "Pa", "Pascals", "pascal", 1.0),
    unit(K::Pressure, "kPa", "Kilopascals", "kilopascal", 1e3),
    unit(K::Pressure, "bar", "Bars", "", 1e5),
    unit(K::Pressure, "atm", "Atmospheres", "atmosphere", 101_325.0),
    unit(
        K::Pressure,
        "psi",
        "Pounds per square inch",
        "",
        6_894.757_293_168,
    ),
    unit(
        K::Pressure,
        "mmHg",
        "Millimeters of mercury",
        "",
        133.322_387_415,
    ),
    unit(K::Force, "N", "Newtons", "newton", 1.0),
    unit(K::Force, "kN", "Kilonewtons", "kilonewton", 1e3),
    unit(K::Force, "lbf", "Pounds of force", "", 4.448_221_615_260_5),
    unit(
        K::Angle,
        "°",
        "Degrees",
        "deg degree",
        std::f64::consts::PI / 180.0,
    ),
    unit(K::Angle, "rad", "Radians", "radian", 1.0),
];

/// A unit by its sign or name. The sign counts first, as it is written: "MB" and "mb", "K" and "k".
pub fn find(word: &str) -> Option<&'static Unit> {
    let word = word.trim();
    if word.is_empty() {
        return None;
    }
    let small = word.to_lowercase();
    UNITS
        .iter()
        .find(|u| u.sign == word)
        .or_else(|| UNITS.iter().find(|u| u.name.to_lowercase() == small))
        .or_else(|| {
            let known = |u: &&Unit| u.also.split(' ').any(|a| !a.is_empty() && a == small);
            UNITS.iter().find(known)
        })
        .or_else(|| UNITS.iter().find(|u| u.sign.to_lowercase() == small))
}

pub fn convert(value: f64, from: &Unit, to: &Unit) -> Result<f64, String> {
    if from.kind != to.kind {
        let (a, b) = (from.kind.label(), to.kind.label());
        return Err(format!("{a} cannot become {}", b.to_lowercase()));
    }
    if from == to {
        return Ok(value);
    }
    Ok((value * from.factor + from.offset - to.offset) / to.factor)
}

/// What one euro was worth on a day, by the three letters of a currency.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Rates {
    /// Like "2026-12-24".
    pub day: String,
    pub per_euro: BTreeMap<String, f64>,
}

/// The daily reference rates of the European Central Bank.
pub const RATES_ADDRESS: &str = "https://www.ecb.europa.eu/stats/eurofxref/eurofxref-daily.xml";

impl Rates {
    /// Reads the file at [`RATES_ADDRESS`].
    pub fn read(xml: &str) -> Option<Self> {
        let doc = crate::model::import_safety::parse_xml(xml).ok()?;
        let mut rates = Self::default();
        rates.per_euro.insert("EUR".to_owned(), 1.0);
        for cube in doc.descendants().filter(|n| n.has_tag_name_local("Cube")) {
            if let Some(day) = cube.attribute("time") {
                rates.day = day.chars().take(10).collect();
            }
            let (Some(code), Some(rate)) = (cube.attribute("currency"), cube.attribute("rate"))
            else {
                continue;
            };
            let good = code.len() == 3 && code.bytes().all(|b| b.is_ascii_uppercase());
            if let Some(rate) = rate
                .parse::<f64>()
                .ok()
                .filter(|r| r.is_finite() && *r > 0.0)
                && good
            {
                rates.per_euro.insert(code.to_owned(), rate);
            }
        }
        (rates.per_euro.len() > 1 && !rates.day.is_empty()).then_some(rates)
    }

    /// The three letters for "usd", "$" or "euros".
    pub fn code(&self, word: &str) -> Option<&str> {
        let upper = word.trim().to_uppercase();
        let code = match upper.as_str() {
            "$" | "DOLLAR" | "DOLLARS" => "USD",
            "€" | "EURO" | "EUROS" => "EUR",
            "£" => "GBP",
            "¥" | "YEN" => "JPY",
            "FRANKEN" | "FRANCS" => "CHF",
            other => other,
        };
        self.per_euro.get_key_value(code).map(|(k, _)| k.as_str())
    }

    pub fn convert(&self, value: f64, from: &str, to: &str) -> Option<f64> {
        Some(value / self.per_euro.get(from)? * self.per_euro.get(to)?)
    }
}

trait LocalName {
    fn has_tag_name_local(&self, name: &str) -> bool;
}

impl LocalName for roxmltree::Node<'_, '_> {
    fn has_tag_name_local(&self, name: &str) -> bool {
        self.is_element() && self.tag_name().name() == name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn to(value: f64, a: &str, b: &str) -> f64 {
        convert(value, find(a).unwrap(), find(b).unwrap()).unwrap()
    }

    #[test]
    fn units_convert_both_ways() {
        assert!((to(1.0, "mile", "km") - 1.609_344).abs() < 1e-12);
        assert!((to(100.0, "°C", "f") - 212.0).abs() < 1e-9);
        assert!((to(-40.0, "f", "c") + 40.0).abs() < 1e-9);
        assert!((to(0.0, "C", "K") - 273.15).abs() < 1e-9);
        assert!((to(5.0, "GB", "MB") - 5000.0).abs() < 1e-9);
        assert!(convert(1.0, find("kg").unwrap(), find("m").unwrap()).is_err());
        for u in UNITS {
            for v in UNITS.iter().filter(|v| v.kind == u.kind) {
                let there = convert(12.5, u, v).unwrap();
                let back = convert(there, v, u).unwrap();
                assert!((back - 12.5).abs() < 1e-6, "{} {}", u.sign, v.sign);
            }
            assert_eq!(find(u.sign), Some(u), "{} is taken", u.sign);
            assert_eq!(find(u.name), Some(u), "{} is taken", u.name);
        }
    }

    #[test]
    fn rates_come_from_the_bank_and_odd_ones_are_left_out() {
        let xml = r#"<g:Envelope xmlns:g="x" xmlns="y"><Cube><Cube time="2026-12-24">
            <Cube currency="USD" rate="1.25"/><Cube currency="JPY" rate="160"/>
            <Cube currency="BAD" rate="-3"/><Cube currency="toolong" rate="2"/></Cube></Cube></g:Envelope>"#;
        let rates = Rates::read(xml).unwrap();
        assert_eq!(rates.day, "2026-12-24");
        assert_eq!(rates.per_euro.len(), 3);
        assert_eq!(rates.convert(10.0, "USD", "JPY"), Some(1280.0));
        assert_eq!(rates.code("$"), Some("USD"));
        assert!(Rates::read("<html>Sorry</html>").is_none());
    }
}
