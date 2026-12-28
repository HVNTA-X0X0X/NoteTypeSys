//! The periodic table, and formulas to look up.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Nonmetal,
    Noble,
    Alkali,
    Earth,
    Metalloid,
    Metal,
    Transition,
    Lanthanide,
    Actinide,
    Unknown,
}

impl Family {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Nonmetal => "Nonmetal",
            Self::Noble => "Noble gas",
            Self::Alkali => "Alkali metal",
            Self::Earth => "Alkaline earth metal",
            Self::Metalloid => "Metalloid",
            Self::Metal => "Other metal",
            Self::Transition => "Transition metal",
            Self::Lanthanide => "Lanthanide",
            Self::Actinide => "Actinide",
            Self::Unknown => "Properties not known",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Element {
    pub number: u8,
    pub symbol: &'static str,
    pub name: &'static str,
    /// Standard atomic weight, or the mass number of the longest-lived isotope.
    pub mass: f64,
    /// Electronegativity after Pauling, 0 if there is none.
    pub negativity: f32,
}

/// Symbol, name, mass, electronegativity.
#[rustfmt::skip]
const TABLE: [(&str, &str, f64, f32); 118] = [
    ("H", "Hydrogen", 1.008, 2.20), ("He", "Helium", 4.0026, 0.0), ("Li", "Lithium", 6.94, 0.98),
    ("Be", "Beryllium", 9.0122, 1.57), ("B", "Boron", 10.81, 2.04), ("C", "Carbon", 12.011, 2.55),
    ("N", "Nitrogen", 14.007, 3.04), ("O", "Oxygen", 15.999, 3.44), ("F", "Fluorine", 18.998, 3.98),
    ("Ne", "Neon", 20.180, 0.0), ("Na", "Sodium", 22.990, 0.93), ("Mg", "Magnesium", 24.305, 1.31),
    ("Al", "Aluminium", 26.982, 1.61), ("Si", "Silicon", 28.085, 1.90), ("P", "Phosphorus", 30.974, 2.19),
    ("S", "Sulfur", 32.06, 2.58), ("Cl", "Chlorine", 35.45, 3.16), ("Ar", "Argon", 39.948, 0.0),
    ("K", "Potassium", 39.098, 0.82), ("Ca", "Calcium", 40.078, 1.00), ("Sc", "Scandium", 44.956, 1.36),
    ("Ti", "Titanium", 47.867, 1.54), ("V", "Vanadium", 50.942, 1.63), ("Cr", "Chromium", 51.996, 1.66),
    ("Mn", "Manganese", 54.938, 1.55), ("Fe", "Iron", 55.845, 1.83), ("Co", "Cobalt", 58.933, 1.88),
    ("Ni", "Nickel", 58.693, 1.91), ("Cu", "Copper", 63.546, 1.90), ("Zn", "Zinc", 65.38, 1.65),
    ("Ga", "Gallium", 69.723, 1.81), ("Ge", "Germanium", 72.630, 2.01), ("As", "Arsenic", 74.922, 2.18),
    ("Se", "Selenium", 78.971, 2.55), ("Br", "Bromine", 79.904, 2.96), ("Kr", "Krypton", 83.798, 3.00),
    ("Rb", "Rubidium", 85.468, 0.82), ("Sr", "Strontium", 87.62, 0.95), ("Y", "Yttrium", 88.906, 1.22),
    ("Zr", "Zirconium", 91.224, 1.33), ("Nb", "Niobium", 92.906, 1.6), ("Mo", "Molybdenum", 95.95, 2.16),
    ("Tc", "Technetium", 98.0, 1.9), ("Ru", "Ruthenium", 101.07, 2.2), ("Rh", "Rhodium", 102.906, 2.28),
    ("Pd", "Palladium", 106.42, 2.20), ("Ag", "Silver", 107.868, 1.93), ("Cd", "Cadmium", 112.414, 1.69),
    ("In", "Indium", 114.818, 1.78), ("Sn", "Tin", 118.710, 1.96), ("Sb", "Antimony", 121.760, 2.05),
    ("Te", "Tellurium", 127.60, 2.1), ("I", "Iodine", 126.904, 2.66), ("Xe", "Xenon", 131.293, 2.60),
    ("Cs", "Caesium", 132.905, 0.79), ("Ba", "Barium", 137.327, 0.89), ("La", "Lanthanum", 138.905, 1.10),
    ("Ce", "Cerium", 140.116, 1.12), ("Pr", "Praseodymium", 140.908, 1.13), ("Nd", "Neodymium", 144.242, 1.14),
    ("Pm", "Promethium", 145.0, 1.13), ("Sm", "Samarium", 150.36, 1.17), ("Eu", "Europium", 151.964, 1.2),
    ("Gd", "Gadolinium", 157.25, 1.20), ("Tb", "Terbium", 158.925, 1.2), ("Dy", "Dysprosium", 162.500, 1.22),
    ("Ho", "Holmium", 164.930, 1.23), ("Er", "Erbium", 167.259, 1.24), ("Tm", "Thulium", 168.934, 1.25),
    ("Yb", "Ytterbium", 173.045, 1.1), ("Lu", "Lutetium", 174.967, 1.27), ("Hf", "Hafnium", 178.486, 1.3),
    ("Ta", "Tantalum", 180.948, 1.5), ("W", "Tungsten", 183.84, 2.36), ("Re", "Rhenium", 186.207, 1.9),
    ("Os", "Osmium", 190.23, 2.2), ("Ir", "Iridium", 192.217, 2.20), ("Pt", "Platinum", 195.084, 2.28),
    ("Au", "Gold", 196.967, 2.54), ("Hg", "Mercury", 200.592, 2.00), ("Tl", "Thallium", 204.38, 1.62),
    ("Pb", "Lead", 207.2, 2.33), ("Bi", "Bismuth", 208.980, 2.02), ("Po", "Polonium", 209.0, 2.0),
    ("At", "Astatine", 210.0, 2.2), ("Rn", "Radon", 222.0, 2.2), ("Fr", "Francium", 223.0, 0.79),
    ("Ra", "Radium", 226.0, 0.9), ("Ac", "Actinium", 227.0, 1.1), ("Th", "Thorium", 232.038, 1.3),
    ("Pa", "Protactinium", 231.036, 1.5), ("U", "Uranium", 238.029, 1.38), ("Np", "Neptunium", 237.0, 1.36),
    ("Pu", "Plutonium", 244.0, 1.28), ("Am", "Americium", 243.0, 1.3), ("Cm", "Curium", 247.0, 1.3),
    ("Bk", "Berkelium", 247.0, 1.3), ("Cf", "Californium", 251.0, 1.3), ("Es", "Einsteinium", 252.0, 1.3),
    ("Fm", "Fermium", 257.0, 1.3), ("Md", "Mendelevium", 258.0, 1.3), ("No", "Nobelium", 259.0, 1.3),
    ("Lr", "Lawrencium", 262.0, 1.3), ("Rf", "Rutherfordium", 267.0, 0.0), ("Db", "Dubnium", 268.0, 0.0),
    ("Sg", "Seaborgium", 269.0, 0.0), ("Bh", "Bohrium", 270.0, 0.0), ("Hs", "Hassium", 269.0, 0.0),
    ("Mt", "Meitnerium", 278.0, 0.0), ("Ds", "Darmstadtium", 281.0, 0.0), ("Rg", "Roentgenium", 282.0, 0.0),
    ("Cn", "Copernicium", 285.0, 0.0), ("Nh", "Nihonium", 286.0, 0.0), ("Fl", "Flerovium", 289.0, 0.0),
    ("Mc", "Moscovium", 290.0, 0.0), ("Lv", "Livermorium", 293.0, 0.0), ("Ts", "Tennessine", 294.0, 0.0),
    ("Og", "Oganesson", 294.0, 0.0),
];

include!("element_data.rs");

impl Element {
    pub fn facts(&self) -> &'static Facts {
        &FACTS[usize::from(self.number) - 1]
    }
}

const NOBLE: [u8; 8] = [0, 2, 10, 18, 36, 54, 86, 118];

pub fn all() -> impl Iterator<Item = Element> {
    (1..=118).filter_map(element)
}

pub fn element(number: u8) -> Option<Element> {
    let (symbol, name, mass, negativity) = *TABLE.get(usize::from(number).checked_sub(1)?)?;
    Some(Element {
        number,
        symbol,
        name,
        mass,
        negativity,
    })
}

pub fn by_symbol(symbol: &str) -> Option<Element> {
    let i = TABLE.iter().position(|e| e.0 == symbol)?;
    element(i as u8 + 1)
}

impl Element {
    pub fn period(&self) -> u8 {
        NOBLE.iter().filter(|n| **n < self.number).count() as u8
    }

    /// 1 to 18, and 0 for the lanthanides and actinides that stand below the table.
    pub fn group(&self) -> u8 {
        let p = usize::from(self.period());
        let (at, long) = (self.number - NOBLE[p - 1], NOBLE[p] - NOBLE[p - 1]);
        match (long, at) {
            (2, 2) => 18,
            (_, 1 | 2) => at,
            (8, _) => at + 10,
            (18, _) => at,
            (_, 3..=16) => 0,
            _ => at - 14,
        }
    }

    pub fn family(&self) -> Family {
        match self.number {
            1 | 6..=9 | 15..=17 | 34 | 35 | 53 => Family::Nonmetal,
            2 | 10 | 18 | 36 | 54 | 86 => Family::Noble,
            5 | 14 | 32 | 33 | 51 | 52 | 85 => Family::Metalloid,
            57..=70 => Family::Lanthanide,
            89..=102 => Family::Actinide,
            109.. => Family::Unknown,
            _ => match self.group() {
                1 => Family::Alkali,
                2 => Family::Earth,
                3..=12 => Family::Transition,
                _ => Family::Metal,
            },
        }
    }

    /// Like `[Ar] 3d⁶ 4s²`.
    pub fn electrons(&self) -> String {
        // Those that do not follow the usual order.
        let odd = match self.number {
            24 => Some("3d5 4s1"),
            29 => Some("3d10 4s1"),
            41 => Some("4d4 5s1"),
            42 => Some("4d5 5s1"),
            44 => Some("4d7 5s1"),
            45 => Some("4d8 5s1"),
            46 => Some("4d10"),
            47 => Some("4d10 5s1"),
            57 => Some("5d1 6s2"),
            58 => Some("4f1 5d1 6s2"),
            64 => Some("4f7 5d1 6s2"),
            78 => Some("4f14 5d9 6s1"),
            79 => Some("4f14 5d10 6s1"),
            89 => Some("6d1 7s2"),
            90 => Some("6d2 7s2"),
            91 => Some("5f2 6d1 7s2"),
            92 => Some("5f3 6d1 7s2"),
            93 => Some("5f4 6d1 7s2"),
            96 => Some("5f7 6d1 7s2"),
            103 => Some("5f14 7s2 7p1"),
            _ => None,
        };
        let p = self.period();
        let core = NOBLE[usize::from(p) - 1];
        let mut shells = String::new();
        if let Some(odd) = odd {
            shells.push_str(odd);
        } else {
            let mut left = self.number - core;
            let mut filled: Vec<(u8, char, u8)> = Vec::new();
            for (n, l, room) in [
                (p, 's', 2),
                (p.wrapping_sub(2), 'f', 14),
                (p - 1, 'd', 10),
                (p, 'p', 6),
            ] {
                let there = match l {
                    'f' => p >= 6,
                    'd' => p >= 4,
                    'p' => p >= 2,
                    _ => true,
                };
                let here = left.min(room);
                if there && here > 0 {
                    filled.push((n, l, here));
                    left -= here;
                }
            }
            filled.sort_by_key(|s| (s.0, s.1 == 'p'));
            let parts: Vec<_> = filled
                .iter()
                .map(|(n, l, c)| format!("{n}{l}{c}"))
                .collect();
            shells = parts.join(" ");
        }
        let mut out = match element(core) {
            Some(e) => format!("[{}]", e.symbol),
            None => String::new(),
        };
        for shell in shells.split(' ') {
            if !out.is_empty() {
                out.push(' ');
            }
            let (name, count) = shell.split_at(2);
            out.push_str(name);
            out.extend(count.bytes().map(|b| {
                [
                    '\u{2070}', '\u{b9}', '\u{b2}', '\u{b3}', '\u{2074}', '\u{2075}', '\u{2076}',
                    '\u{2077}', '\u{2078}', '\u{2079}',
                ][usize::from(b - b'0')]
            }));
        }
        out
    }
}

pub struct Formula {
    pub name: &'static str,
    pub latex: &'static str,
    /// What the letters mean, if that is not clear.
    pub about: &'static str,
}

const fn f(name: &'static str, latex: &'static str, about: &'static str) -> Formula {
    Formula { name, latex, about }
}

/// Subject, chapter and formulas.
#[rustfmt::skip]
pub const SHEETS: &[(&str, &str, &[Formula])] = &[
    ("Maths", "Algebra", &[
        f("Quadratic formula", r"x = \frac{-b \pm \sqrt{b^2 - 4ac}}{2a}", "for ax² + bx + c = 0"),
        f("Binomials", r"(a \pm b)^2 = a^2 \pm 2ab + b^2", ""),
        f("Difference of squares", r"a^2 - b^2 = (a + b)(a - b)", ""),
        f("Powers", r"a^m \cdot a^n = a^{m+n}", ""),
        f("Roots as powers", r"\sqrt[n]{a^m} = a^{\frac{m}{n}}", ""),
        f("Logarithm of a product", r"\log(xy) = \log x + \log y", ""),
        f("Change of base", r"\log_a x = \frac{\ln x}{\ln a}", ""),
        f("Cube of a sum", r"(a + b)^3 = a^3 + 3a^2 b + 3ab^2 + b^3", ""),
        f("Vieta", r"x_1 + x_2 = -p \quad x_1 x_2 = q", "for x² + px + q = 0"),
    ]),
    ("Maths", "Sequences", &[
        f("Arithmetic sum", r"S_n = \frac{n}{2}(a_1 + a_n)", ""),
        f("Geometric sum", r"S_n = a_1 \frac{1 - q^n}{1 - q}", "q is not 1"),
        f("Endless geometric series", r"S = \frac{a_1}{1 - q}", "for |q| < 1"),
    ]),
    ("Maths", "Geometry", &[
        f("Pythagoras", r"a^2 + b^2 = c^2", "c is opposite the right angle"),
        f("Circle", r"A = \pi r^2 \quad U = 2 \pi r", ""),
        f("Sphere", r"V = \frac{4}{3} \pi r^3 \quad A = 4 \pi r^2", ""),
        f("Cylinder", r"V = \pi r^2 h", ""),
        f("Cone", r"V = \frac{1}{3} \pi r^2 h", ""),
    ]),
    ("Maths", "Trigonometry", &[
        f("Law of sines", r"\frac{a}{\sin \alpha} = \frac{b}{\sin \beta} = \frac{c}{\sin \gamma}", ""),
        f("Law of cosines", r"c^2 = a^2 + b^2 - 2ab \cos \gamma", ""),
        f("Identity", r"\sin^2 x + \cos^2 x = 1", ""),
        f("Double angle", r"\sin 2x = 2 \sin x \cos x", ""),
        f("Sum of angles", r"\sin(x + y) = \sin x \cos y + \cos x \sin y", ""),
    ]),
    ("Maths", "Calculus", &[
        f("Derivative", r"f'(x) = \lim_{h \to 0} \frac{f(x + h) - f(x)}{h}", ""),
        f("Power rule", r"(x^n)' = n x^{n-1}", ""),
        f("Product rule", r"(uv)' = u'v + uv'", ""),
        f("Quotient rule", r"\left(\frac{u}{v}\right)' = \frac{u'v - uv'}{v^2}", ""),
        f("Chain rule", r"(f(g(x)))' = f'(g(x)) \cdot g'(x)", ""),
        f("Fundamental theorem", r"\int_a^b f(x) \, dx = F(b) - F(a)", "F' = f"),
        f("By parts", r"\int u v' \, dx = uv - \int u' v \, dx", ""),
        f("Taylor series", r"f(x) = \sum_{n=0}^{\infty} \frac{f^{(n)}(a)}{n!} (x - a)^n", ""),
        f("Derivatives", r"(\sin x)' = \cos x \quad (e^x)' = e^x \quad (\ln x)' = \frac{1}{x}", ""),
        f("Integrals", r"\int x^n \, dx = \frac{x^{n+1}}{n+1} + C", "n is not −1"),
    ]),
    ("Maths", "Vectors", &[
        f("Length", r"|\vec{a}| = \sqrt{a_1^2 + a_2^2 + a_3^2}", ""),
        f("Dot product", r"\vec{a} \cdot \vec{b} = |\vec{a}| |\vec{b}| \cos \varphi", ""),
        f("Cross product", r"|\vec{a} \times \vec{b}| = |\vec{a}| |\vec{b}| \sin \varphi", ""),
    ]),
    ("Statistics", "Data", &[
        f("Mean", r"\bar{x} = \frac{1}{n} \sum_{i=1}^{n} x_i", ""),
        f("Sample variance", r"s^2 = \frac{1}{n - 1} \sum_{i=1}^{n} (x_i - \bar{x})^2", ""),
        f("Correlation", r"r = \frac{\sum (x_i - \bar{x})(y_i - \bar{y})}{\sqrt{\sum (x_i - \bar{x})^2 \sum (y_i - \bar{y})^2}}", ""),
    ]),
    ("Statistics", "Probability", &[
        f("Combinations", r"\binom{n}{k} = \frac{n!}{k! (n - k)!}", ""),
        f("Bayes", r"P(A|B) = \frac{P(B|A) P(A)}{P(B)}", ""),
        f("Binomial distribution", r"P(X = k) = \binom{n}{k} p^k (1 - p)^{n - k}", ""),
        f("Normal distribution", r"f(x) = \frac{1}{\sigma \sqrt{2 \pi}} e^{-\frac{(x - \mu)^2}{2 \sigma^2}}", ""),
    ]),
    ("Maths", "Coordinates", &[
        f("Distance of two points", r"d = \sqrt{(x_2 - x_1)^2 + (y_2 - y_1)^2}", ""),
        f("Midpoint", r"M = \left( \frac{x_1 + x_2}{2}, \frac{y_1 + y_2}{2} \right)", ""),
        f("Slope", r"m = \frac{y_2 - y_1}{x_2 - x_1}", ""),
        f("Straight line", r"y = m x + b", ""),
        f("Circle equation", r"(x - a)^2 + (y - b)^2 = r^2", ""),
    ]),
    ("Physics", "Mechanics", &[
        f("Constant acceleration", r"s = v_0 t + \frac{1}{2} a t^2", "s in m, v in m/s, a in m/s²"),
        f("Without time", r"v^2 = v_0^2 + 2as", ""),
        f("Newton's second law", r"F = m a", "F in N, m in kg"),
        f("Work", r"W = F s \cos \alpha", "W in J"),
        f("Energy of movement", r"E = \frac{1}{2} m v^2", "E in J"),
        f("Energy of height", r"E = m g h", "g = 9.81 m/s²"),
        f("Power", r"P = \frac{W}{t}", "P in W"),
        f("Momentum", r"p = m v", ""),
        f("Circular motion", r"F = \frac{m v^2}{r} = m \omega^2 r", ""),
        f("Gravitation", r"F = G \frac{m_1 m_2}{r^2}", "G = 6.674 · 10⁻¹¹ N m²/kg²"),
        f("Spring", r"F = D s \quad E = \frac{1}{2} D s^2", ""),
        f("Uniform motion", r"s = v t", ""),
        f("Density", r"\rho = \frac{m}{V}", ""),
        f("Pressure", r"p = \frac{F}{A}", "p in Pa"),
        f("Pressure in a liquid", r"p = \rho g h", ""),
        f("Buoyancy", r"F = \rho V g", ""),
        f("Friction", r"F = \mu F_N", ""),
    ]),
    ("Physics", "Heat", &[
        f("Heat", r"Q = c m \Delta T", "water: c = 4182 J/(kg K)"),
        f("Ideal gas", r"p V = n R T", "R = 8.314 J/(mol K)"),
        f("First law", r"\Delta U = Q + W", ""),
        f("Best efficiency", r"\eta = 1 - \frac{T_c}{T_h}", "temperatures in K"),
    ]),
    ("Physics", "Electricity", &[
        f("Ohm's law", r"U = R I", "U in V, R in Ω, I in A"),
        f("Power", r"P = U I = R I^2", ""),
        f("In a row", r"R = R_1 + R_2 + R_3", ""),
        f("Side by side", r"\frac{1}{R} = \frac{1}{R_1} + \frac{1}{R_2}", ""),
        f("Coulomb's law", r"F = \frac{1}{4 \pi \varepsilon_0} \frac{q_1 q_2}{r^2}", ""),
        f("Capacitor", r"C = \frac{Q}{U} \quad E = \frac{1}{2} C U^2", "C in F"),
        f("Force on a charge", r"F = q v B \sin \alpha", "B in T"),
        f("Induction", r"U = -N \frac{\Delta \Phi}{\Delta t}", ""),
        f("Charge", r"Q = I t", ""),
        f("Transformer", r"\frac{U_1}{U_2} = \frac{N_1}{N_2}", ""),
    ]),
    ("Physics", "Waves and light", &[
        f("Speed of a wave", r"v = \lambda f", ""),
        f("Pendulum", r"T = 2 \pi \sqrt{\frac{l}{g}}", ""),
        f("Refraction", r"n_1 \sin \alpha = n_2 \sin \beta", ""),
        f("Lens", r"\frac{1}{f} = \frac{1}{g} + \frac{1}{b}", ""),
        f("Doppler effect", r"f' = f \frac{v}{v \mp v_s}", ""),
    ]),
    ("Physics", "Modern physics", &[
        f("Energy of light", r"E = h f", "h = 6.626 · 10⁻³⁴ J s"),
        f("Mass and energy", r"E = m c^2", "c = 299 792 458 m/s"),
        f("Matter waves", r"\lambda = \frac{h}{p}", ""),
        f("Decay", r"N(t) = N_0 e^{-\lambda t}", ""),
        f("Half-life", r"t_{1/2} = \frac{\ln 2}{\lambda}", ""),
        f("Photoelectric effect", r"E_{kin} = h f - W", ""),
    ]),
    ("Physics", "Constants", &[
        f("Speed of light", r"c = 299 \, 792 \, 458 \, m/s", ""),
        f("Gravitational constant", r"G = 6.674 \cdot 10^{-11} \, N m^2/kg^2", ""),
        f("Planck constant", r"h = 6.626 \cdot 10^{-34} \, J s", ""),
        f("Elementary charge", r"e = 1.602 \cdot 10^{-19} \, C", ""),
        f("Boltzmann constant", r"k = 1.381 \cdot 10^{-23} \, J/K", ""),
        f("Avogadro constant", r"N_A = 6.022 \cdot 10^{23} \, mol^{-1}", ""),
        f("Gas constant", r"R = 8.314 \, J/(mol K)", ""),
        f("Electric constant", r"\varepsilon_0 = 8.854 \cdot 10^{-12} \, F/m", ""),
        f("Magnetic constant", r"\mu_0 = 1.257 \cdot 10^{-6} \, N/A^2", ""),
        f("Electron mass", r"m_e = 9.109 \cdot 10^{-31} \, kg", ""),
        f("Proton mass", r"m_p = 1.673 \cdot 10^{-27} \, kg", ""),
        f("Standard gravity", r"g = 9.807 \, m/s^2", ""),
    ]),
    ("Chemistry", "Amounts", &[
        f("Amount", r"n = \frac{m}{M}", "n in mol, M in g/mol"),
        f("Concentration", r"c = \frac{n}{V}", "c in mol/L"),
        f("Particles", r"N = n N_A", "6.022 · 10²³ per mol"),
        f("Dilution", r"c_1 V_1 = c_2 V_2", ""),
    ]),
    ("Chemistry", "Acids and balance", &[
        f("pH", r"pH = -\log_{10} [H^+]", ""),
        f("Water", r"pH + pOH = 14", "at 25 °C"),
        f("Buffer", r"pH = pK_a + \log_{10} \frac{[A^-]}{[HA]}", ""),
        f("Equilibrium", r"K_c = \frac{[C]^c [D]^d}{[A]^a [B]^b}", "for aA + bB ⇌ cC + dD"),
    ]),
    ("Chemistry", "Energy and speed", &[
        f("Gibbs energy", r"\Delta G = \Delta H - T \Delta S", ""),
        f("Arrhenius", r"k = A e^{-\frac{E_a}{R T}}", ""),
        f("Nernst", r"E = E^0 - \frac{R T}{z F} \ln Q", "F = 96 485 C/mol"),
    ]),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_element_has_a_place_of_its_own() {
        let mut seen = std::collections::HashSet::new();
        for e in all() {
            assert!((1..=7).contains(&e.period()), "{}", e.symbol);
            if e.group() > 0 {
                assert!(seen.insert((e.period(), e.group())), "{}", e.symbol);
            }
        }
        assert_eq!(seen.len(), 118 - 28);
        let at = |s: &str| {
            by_symbol(s)
                .map(|e| (e.number, e.period(), e.group()))
                .unwrap()
        };
        assert_eq!(at("He"), (2, 1, 18));
        assert_eq!(at("Al"), (13, 3, 13));
        assert_eq!(at("Fe"), (26, 4, 8));
        assert_eq!(at("Lu"), (71, 6, 3));
        assert_eq!(at("Au"), (79, 6, 11));
        assert_eq!(at("Og"), (118, 7, 18));
    }

    #[test]
    fn electrons_add_up() {
        let shells = |s: &str| by_symbol(s).unwrap().electrons();
        assert_eq!(shells("H"), "1s¹");
        assert_eq!(shells("Fe"), "[Ar] 3d⁶ 4s²");
        assert_eq!(shells("Cu"), "[Ar] 3d¹⁰ 4s¹");
        assert_eq!(shells("Pb"), "[Xe] 4f¹⁴ 5d¹⁰ 6s² 6p²");
        let value = |c: char| "⁰¹²³⁴⁵⁶⁷⁸⁹".chars().position(|d| d == c).map(|p| p as u32);
        for e in all() {
            let text = e.electrons();
            let mut sum = u32::from(NOBLE[usize::from(e.period()) - 1]);
            for shell in text.split(' ').filter(|p| !p.starts_with('[')) {
                sum += shell.chars().filter_map(value).fold(0, |n, d| n * 10 + d);
            }
            assert_eq!(sum, u32::from(e.number), "{} {text}", e.symbol);
        }
    }

    #[test]
    fn every_formula_can_be_drawn() {
        for f in SHEETS.iter().flat_map(|s| s.2) {
            let drawn = crate::engine::latex_svg::latex_to_svg(f.latex, "#111111", 24.0);
            assert!(drawn.is_ok(), "{}: {:?}", f.name, drawn.err());
        }
    }
}
