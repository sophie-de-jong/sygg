//! Primitive constants: reals, exact rationals, complex scalars, vectors and
//! matrices.
//!
//! The types here are deliberately ordered and hashable so they can be stored
//! directly in an egg language.  `Real` wraps `f64` with an exactness marker
//! and rejects non-finite values; `Rational` stores exact arbitrary-precision
//! rationals.

use std::cmp::Ordering;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::str::FromStr;

use num_rational::BigRational;
use num_traits::{ToPrimitive, Zero};

/// A finite, totally ordered floating point number.
///
/// The `exact` bit records whether the value is meant to be treated as an
/// exact value by the exact-values extraction strategy.  Normal literals are
/// exact; a literal written with `~` is explicitly approximate.
#[derive(Clone, Copy, Debug)]
pub struct Real {
    value: f64,
    exact: bool,
}

#[allow(clippy::should_implement_trait)]
impl Real {
    /// Create a finite exact real.  NaN and infinities are rejected.
    pub fn new(value: f64) -> Option<Self> {
        Self::with_exact(value, true)
    }

    /// Create a finite approximate real.  NaN and infinities are rejected.
    pub fn approximate(value: f64) -> Option<Self> {
        Self::with_exact(value, false)
    }

    pub fn with_exact(value: f64, exact: bool) -> Option<Self> {
        if !value.is_finite() {
            return None;
        }
        // Normalize -0.0 so equality and hashing stay coherent.
        Some(Self {
            value: if value == 0.0 { 0.0 } else { value },
            exact,
        })
    }

    pub fn get(self) -> f64 {
        self.value
    }

    pub fn is_exact(self) -> bool {
        self.exact
    }

    pub fn combine_exact(self, other: Self) -> bool {
        self.exact && other.exact
    }

    pub fn add(self, other: Self) -> Option<Self> {
        Self::with_exact(self.value + other.value, self.combine_exact(other))
    }

    pub fn sub(self, other: Self) -> Option<Self> {
        Self::with_exact(self.value - other.value, self.combine_exact(other))
    }

    pub fn mul(self, other: Self) -> Option<Self> {
        Self::with_exact(self.value * other.value, self.combine_exact(other))
    }

    pub fn div(self, other: Self) -> Option<Self> {
        if other.value == 0.0 {
            return None;
        }
        let result = self.value / other.value;
        let exact = self.combine_exact(other) && result.fract() == 0.0;
        Self::with_exact(result, exact)
    }

    pub fn pow(self, other: Self) -> Option<Self> {
        let value = self.value;
        let exponent = other.value;
        if value < 0.0 && exponent.fract() != 0.0 {
            if (exponent - 1.0 / 3.0).abs() < 1e-12 {
                return Self::with_exact(value.cbrt(), self.exact);
            }
            return None;
        }
        let exact = self.combine_exact(other) && exponent.fract() == 0.0;
        Self::with_exact(value.powf(exponent), exact)
    }

    pub fn neg(self) -> Option<Self> {
        Self::with_exact(-self.value, self.exact)
    }
}

impl PartialEq for Real {
    fn eq(&self, other: &Self) -> bool {
        self.value.to_bits() == other.value.to_bits() && self.exact == other.exact
    }
}

impl Eq for Real {}

impl Hash for Real {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.value.to_bits().hash(state);
        self.exact.hash(state);
    }
}

impl PartialOrd for Real {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Real {
    fn cmp(&self, other: &Self) -> Ordering {
        self.value
            .total_cmp(&other.value)
            .then_with(|| self.exact.cmp(&other.exact))
    }
}

impl fmt::Display for Real {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let value = self.get();

        if !self.exact {
            if value < 0.0 {
                f.write_str("-~")?;
            } else {
                f.write_str("~")?;
            }
        }

        if value == 0.0 {
            return f.write_str("0");
        }

        let display_value = if !self.exact && value < 0.0 {
            -value
        } else {
            value
        };
        let magnitude = display_value.abs();
        if magnitude >= 1e15 || magnitude < 1e-9 {
            let text = format!("{display_value:.9e}");
            if let Some((mantissa, exponent)) = text.split_once('e') {
                let mantissa = trim_decimal(mantissa);
                let exponent = exponent.parse::<i32>().unwrap_or(0);
                return write!(f, "{mantissa}e{exponent}");
            }
            return f.write_str(&text);
        }

        f.write_str(trim_decimal(&format!("{display_value:.12}")))
    }
}

fn trim_decimal(text: &str) -> &str {
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.')
    } else {
        text
    }
}

impl FromStr for Real {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let s = s.trim();
        let (s, exact) = s
            .strip_prefix('~')
            .map_or((s, true), |without_tilde| (without_tilde, false));
        let value: f64 = s
            .parse()
            .map_err(|_| format!("`{s}` is not a real number"))?;
        Real::with_exact(value, exact).ok_or_else(|| format!("`{s}` is not a finite real number"))
    }
}

/// An exact arbitrary-precision rational number.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Rational(BigRational);

impl Rational {
    pub fn new(numerator: i64, denominator: i64) -> Option<Self> {
        if denominator == 0 {
            return None;
        }
        Some(Self(BigRational::new(numerator.into(), denominator.into())))
    }

    pub fn from_integer(value: i64) -> Self {
        Self(BigRational::from_integer(value.into()))
    }

    pub fn from_big(value: BigRational) -> Self {
        Self(value)
    }

    pub fn to_f64(&self) -> Option<f64> {
        self.0.to_f64().filter(|value| value.is_finite())
    }

    pub fn is_integer(&self) -> bool {
        self.0.is_integer()
    }

    pub fn is_zero(&self) -> bool {
        self.0.is_zero()
    }

    pub fn add(&self, other: &Self) -> Self {
        Self(self.0.clone() + other.0.clone())
    }

    pub fn sub(&self, other: &Self) -> Self {
        Self(self.0.clone() - other.0.clone())
    }

    pub fn mul(&self, other: &Self) -> Self {
        Self(self.0.clone() * other.0.clone())
    }

    pub fn div(&self, other: &Self) -> Option<Self> {
        if other.is_zero() {
            return None;
        }
        Some(Self(self.0.clone() / other.0.clone()))
    }

    pub fn pow_i64(&self, exponent: i64) -> Option<Self> {
        if exponent == 0 {
            return Some(Self::from_integer(1));
        }
        let negative = exponent < 0;
        let mut power = exponent.unsigned_abs();
        let mut base = self.clone();
        let mut result = Self::from_integer(1);
        while power > 0 {
            if power & 1 == 1 {
                result = result.mul(&base);
            }
            power >>= 1;
            if power > 0 {
                base = base.mul(&base);
            }
        }
        if negative {
            Some(Self::from_integer(1)).and_then(|one| one.div(&result))
        } else {
            Some(result)
        }
    }

    pub fn neg(&self) -> Self {
        Self(-self.0.clone())
    }
}

impl fmt::Display for Rational {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl FromStr for Rational {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        value
            .parse::<BigRational>()
            .map(Self)
            .map_err(|_| format!("`{value}` is not a rational number"))
    }
}

/// A complex scalar with exactness-aware real and imaginary components.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ComplexNumber {
    re: Real,
    im: Real,
}

impl ComplexNumber {
    pub fn new(re: Real, im: Real) -> Self {
        Self { re, im }
    }

    pub fn re(self) -> Real {
        self.re
    }

    pub fn im(self) -> Real {
        self.im
    }

    pub fn is_real(self) -> bool {
        self.im.get() == 0.0
    }

    pub fn is_exact(self) -> bool {
        self.re.is_exact() && self.im.is_exact()
    }

    pub(crate) fn as_complex64(self) -> num_complex::Complex64 {
        num_complex::Complex64::new(self.re.get(), self.im.get())
    }

    fn from_complex64(value: num_complex::Complex64, exact: bool) -> Option<Self> {
        let snap = |value: f64| {
            if value.abs() < 1e-12 {
                0.0
            } else if (value - value.round()).abs() < 1e-12 {
                value.round()
            } else {
                value
            }
        };
        let re = snap(value.re);
        let im = snap(value.im);
        let exact = exact && re.fract() == 0.0 && im.fract() == 0.0;
        Some(Self {
            re: Real::with_exact(re, exact)?,
            im: Real::with_exact(im, exact)?,
        })
    }
}

impl fmt::Display for ComplexNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let re = self.re;
        let im = self.im;
        if im.get() == 0.0 {
            return write!(f, "{re}");
        }

        let write_term = |f: &mut fmt::Formatter<'_>, magnitude: Real| -> fmt::Result {
            if magnitude.get() == 1.0 && magnitude.is_exact() {
                f.write_str("i")
            } else {
                write!(f, "{magnitude} * i")
            }
        };

        if re.get() == 0.0 {
            if im.get() < 0.0 {
                f.write_str("-")?;
                return write_term(f, Real::with_exact(-im.get(), im.is_exact()).unwrap());
            }
            return write_term(f, im);
        }

        if im.get() < 0.0 {
            write!(f, "{re} - ")?;
            write_term(f, Real::with_exact(-im.get(), im.is_exact()).unwrap())
        } else {
            write!(f, "{re} + ")?;
            write_term(f, im)
        }
    }
}

/// A dense row-major matrix.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Matrix {
    rows: usize,
    cols: usize,
    data: Vec<Real>,
}

impl Matrix {
    pub fn new(rows: usize, cols: usize, data: Vec<Real>) -> Option<Self> {
        if rows.checked_mul(cols)? != data.len() {
            return None;
        }
        Some(Self { rows, cols, data })
    }

    pub fn from_rows(rows: Vec<Vec<Real>>) -> Option<Self> {
        let row_count = rows.len();
        let col_count = rows.first().map_or(0, Vec::len);
        if rows.iter().any(|row| row.len() != col_count) {
            return None;
        }
        let data = rows.into_iter().flatten().collect();
        Self::new(row_count, col_count, data)
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    pub fn cols(&self) -> usize {
        self.cols
    }

    pub fn data(&self) -> &[Real] {
        &self.data
    }

    pub fn row(&self, row: usize) -> &[Real] {
        &self.data[row * self.cols..(row + 1) * self.cols]
    }

    pub fn get(&self, row: usize, col: usize) -> Real {
        self.data[row * self.cols + col]
    }

    pub fn identity(size: usize) -> Self {
        let mut data = vec![Real::new(0.0).unwrap(); size * size];
        for i in 0..size {
            data[i * size + i] = Real::new(1.0).unwrap();
        }
        Self::new(size, size, data).unwrap()
    }

    pub fn transpose(&self) -> Self {
        let mut data = Vec::with_capacity(self.data.len());
        for col in 0..self.cols {
            for row in 0..self.rows {
                data.push(self.get(row, col));
            }
        }
        Self::new(self.cols, self.rows, data).unwrap()
    }

    pub fn zip_map<F>(&self, other: &Self, mut f: F) -> Option<Self>
    where
        F: FnMut(f64, f64) -> Option<f64>,
    {
        if self.rows != other.rows || self.cols != other.cols {
            return None;
        }
        let data = self
            .data
            .iter()
            .zip(&other.data)
            .map(|(a, b)| f(a.get(), b.get()).and_then(Real::new))
            .collect::<Option<Vec<_>>>()?;
        Self::new(self.rows, self.cols, data)
    }

    pub fn map<F>(&self, mut f: F) -> Option<Self>
    where
        F: FnMut(f64) -> Option<f64>,
    {
        let data = self
            .data
            .iter()
            .map(|a| f(a.get()).and_then(Real::new))
            .collect::<Option<Vec<_>>>()?;
        Self::new(self.rows, self.cols, data)
    }

    pub fn add(&self, other: &Self) -> Option<Self> {
        self.zip_map(other, |a, b| Some(a + b))
    }

    pub fn sub(&self, other: &Self) -> Option<Self> {
        self.zip_map(other, |a, b| Some(a - b))
    }

    pub fn scale(&self, factor: f64) -> Option<Self> {
        self.map(|value| Some(value * factor))
    }

    pub fn matmul(&self, other: &Self) -> Option<Self> {
        if self.cols != other.rows {
            return None;
        }
        let mut data = Vec::with_capacity(self.rows * other.cols);
        for row in 0..self.rows {
            for col in 0..other.cols {
                let mut sum = 0.0;
                for k in 0..self.cols {
                    sum += self.get(row, k).get() * other.get(k, col).get();
                }
                data.push(Real::new(sum)?);
            }
        }
        Self::new(self.rows, other.cols, data)
    }

    pub fn mul_vector(&self, vector: &[Real]) -> Option<Vec<Real>> {
        if self.cols != vector.len() {
            return None;
        }
        let mut result = Vec::with_capacity(self.rows);
        for row in 0..self.rows {
            let mut sum = 0.0;
            for (col, value) in vector.iter().enumerate() {
                sum += self.get(row, col).get() * value.get();
            }
            result.push(Real::new(sum)?);
        }
        Some(result)
    }

    pub fn determinant(&self) -> Option<Real> {
        if self.rows != self.cols {
            return None;
        }
        match self.rows {
            0 => Real::new(1.0),
            1 => Some(self.get(0, 0)),
            2 => Real::new(
                self.get(0, 0).get() * self.get(1, 1).get()
                    - self.get(0, 1).get() * self.get(1, 0).get(),
            ),
            n => {
                // Laplace expansion.  Constant matrices in a calculator are
                // expected to be small.
                let mut sum = 0.0;
                for col in 0..n {
                    let mut minor = Vec::with_capacity((n - 1) * (n - 1));
                    for row in 1..n {
                        for inner_col in 0..n {
                            if inner_col != col {
                                minor.push(self.get(row, inner_col));
                            }
                        }
                    }
                    let minor = Matrix::new(n - 1, n - 1, minor)?;
                    let sign = if col % 2 == 0 { 1.0 } else { -1.0 };
                    sum += sign * self.get(0, col).get() * minor.determinant()?.get();
                }
                Real::new(sum)
            }
        }
    }

    pub fn pow(&self, exponent: i64) -> Option<Self> {
        if self.rows != self.cols || exponent < 0 {
            return None;
        }
        let mut result = Self::identity(self.rows);
        let mut base = self.clone();
        let mut power = exponent as u64;
        while power > 0 {
            if power & 1 == 1 {
                result = result.matmul(&base)?;
            }
            power >>= 1;
            if power > 0 {
                base = base.matmul(&base)?;
            }
        }
        Some(result)
    }
}

impl fmt::Display for Matrix {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[")?;
        for row in 0..self.rows {
            if row > 0 {
                f.write_str("; ")?;
            }
            for col in 0..self.cols {
                if col > 0 {
                    f.write_str(", ")?;
                }
                write!(f, "{}", self.get(row, col))?;
            }
        }
        f.write_str("]")
    }
}

/// A primitive constant value.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Constant {
    Real(Real),
    Rational(Rational),
    Complex(ComplexNumber),
    Vector(Vec<Real>),
    Matrix(Matrix),
}

impl Constant {
    pub fn real(value: f64) -> Option<Self> {
        Real::new(value).map(Constant::Real)
    }

    pub fn approximate(value: f64) -> Option<Self> {
        Real::approximate(value).map(Constant::Real)
    }

    pub fn rational(value: Rational) -> Self {
        if value.is_integer()
            && let Some(value) = value.to_f64().and_then(Real::new)
        {
            Constant::Real(value)
        } else {
            Constant::Rational(value)
        }
    }

    pub(crate) fn scalar_f64(&self) -> Option<f64> {
        match self {
            Constant::Real(value) => Some(value.get()),
            Constant::Rational(value) => value.to_f64(),
            _ => None,
        }
    }

    pub fn complex(re: Real, im: Real) -> Self {
        if im.get() == 0.0 {
            Constant::Real(re)
        } else {
            Constant::Complex(ComplexNumber::new(re, im))
        }
    }

    pub fn as_rational(&self) -> Option<Rational> {
        match self {
            Constant::Rational(value) => Some(value.clone()),
            Constant::Real(value) if value.is_exact() && value.get().fract() == 0.0 => {
                value.get().to_i64().map(Rational::from_integer)
            }
            _ => None,
        }
    }

    pub fn with_exactness(self, exact: bool) -> Self {
        match self {
            Constant::Real(value) => Real::with_exact(value.get(), exact)
                .map(Constant::Real)
                .unwrap_or(Constant::Real(value)),
            Constant::Rational(value) if exact => Constant::Rational(value),
            Constant::Rational(value) => value
                .to_f64()
                .and_then(Real::approximate)
                .map(Constant::Real)
                .unwrap_or(Constant::Rational(value)),
            Constant::Complex(value) => {
                let re = Real::with_exact(value.re().get(), exact).unwrap_or(value.re());
                let im = Real::with_exact(value.im().get(), exact).unwrap_or(value.im());
                Constant::complex(re, im)
            }
            Constant::Vector(values) => Constant::Vector(
                values
                    .into_iter()
                    .map(|value| Real::with_exact(value.get(), exact).unwrap_or(value))
                    .collect(),
            ),
            Constant::Matrix(matrix) => Constant::Matrix(
                matrix
                    .map(|value| Real::with_exact(value, exact).map(Real::get))
                    .unwrap_or(matrix),
            ),
        }
    }

    pub fn as_complex(&self) -> Option<ComplexNumber> {
        match self {
            Constant::Real(value) => Some(ComplexNumber::new(*value, Real::new(0.0).unwrap())),
            Constant::Rational(value) => Some(ComplexNumber::new(
                Real::approximate(value.to_f64()?).unwrap(),
                Real::new(0.0).unwrap(),
            )),
            Constant::Complex(value) => Some(*value),
            _ => None,
        }
    }

    pub fn is_exact(&self) -> bool {
        match self {
            Constant::Real(value) => value.is_exact(),
            Constant::Rational(_) => true,
            Constant::Complex(value) => value.is_exact(),
            Constant::Vector(values) => values.iter().all(|value| value.is_exact()),
            Constant::Matrix(matrix) => matrix.data().iter().all(|value| value.is_exact()),
        }
    }

    pub fn vector(values: Vec<Real>) -> Self {
        Constant::Vector(values)
    }

    pub fn matrix(matrix: Matrix) -> Self {
        Constant::Matrix(matrix)
    }

    pub fn as_real(&self) -> Option<Real> {
        match self {
            Constant::Real(value) => Some(*value),
            Constant::Rational(value) => value.to_f64().and_then(Real::approximate),
            _ => None,
        }
    }

    pub fn as_vector(&self) -> Option<&[Real]> {
        match self {
            Constant::Vector(values) => Some(values),
            _ => None,
        }
    }

    pub fn as_matrix(&self) -> Option<&Matrix> {
        match self {
            Constant::Matrix(matrix) => Some(matrix),
            _ => None,
        }
    }

    pub fn map_reals<F>(&self, mut f: F) -> Option<Self>
    where
        F: FnMut(f64) -> Option<f64>,
    {
        match self {
            Constant::Real(value) => f(value.get()).and_then(Real::new).map(Constant::Real),
            Constant::Rational(value) => value
                .to_f64()
                .and_then(&mut f)
                .and_then(Real::new)
                .map(Constant::Real),
            Constant::Vector(values) => values
                .iter()
                .map(|value| f(value.get()).and_then(Real::new))
                .collect::<Option<Vec<_>>>()
                .map(Constant::Vector),
            Constant::Matrix(matrix) => matrix.map(f).map(Constant::Matrix),
            Constant::Complex(_) => None,
        }
    }

    pub fn zip_map<F>(&self, other: &Self, mut f: F) -> Option<Self>
    where
        F: FnMut(f64, f64) -> Option<f64>,
    {
        match (self, other) {
            (Constant::Real(a), Constant::Real(b)) => {
                f(a.get(), b.get()).and_then(Real::new).map(Constant::Real)
            }
            (Constant::Vector(a), Constant::Vector(b)) if a.len() == b.len() => a
                .iter()
                .zip(b)
                .map(|(a, b)| f(a.get(), b.get()).and_then(Real::new))
                .collect::<Option<Vec<_>>>()
                .map(Constant::Vector),
            (Constant::Matrix(a), Constant::Matrix(b)) => a.zip_map(b, f).map(Constant::Matrix),
            _ => None,
        }
    }

    fn complex_value(&self) -> Option<num_complex::Complex64> {
        self.as_complex().map(ComplexNumber::as_complex64)
    }

    fn complex_result(value: num_complex::Complex64, exact: bool) -> Option<Self> {
        let value = ComplexNumber::from_complex64(value, exact)?;
        Some(Constant::complex(value.re, value.im))
    }

    fn complex_exact(&self, other: &Self) -> bool {
        self.is_exact() && other.is_exact()
    }

    pub fn add(&self, other: &Self) -> Option<Self> {
        if (matches!(self, Constant::Rational(_)) || matches!(other, Constant::Rational(_)))
            && let (Some(left), Some(right)) = (self.as_rational(), other.as_rational())
        {
            return Some(Constant::rational(left.add(&right)));
        }
        if let (Some(left), Some(right)) = (self.complex_value(), other.complex_value())
            && (matches!(self, Constant::Complex(_)) || matches!(other, Constant::Complex(_)))
        {
            let value = match "add" {
                "add" => left + right,
                "sub" => left - right,
                "mul" => left * right,
                "div" => {
                    if right.norm_sqr() == 0.0 {
                        return None;
                    }
                    left / right
                }
                _ => unreachable!(),
            };
            return Self::complex_result(value, self.complex_exact(other));
        }

        match (self, other) {
            (Constant::Real(a), Constant::Real(b)) => a.add(*b).map(Constant::Real),
            (Constant::Vector(a), Constant::Vector(b)) if a.len() == b.len() => a
                .iter()
                .zip(b)
                .map(|(a, b)| Real::new(a.get() + b.get()))
                .collect::<Option<Vec<_>>>()
                .map(Constant::Vector),
            (Constant::Matrix(a), Constant::Matrix(b)) => a.add(b).map(Constant::Matrix),
            (Constant::Rational(a), Constant::Real(b)) => a
                .to_f64()
                .and_then(Real::approximate)
                .and_then(|a| a.add(*b))
                .map(Constant::Real),
            (Constant::Real(a), Constant::Rational(b)) => b
                .to_f64()
                .and_then(Real::approximate)
                .and_then(|b| a.add(b))
                .map(Constant::Real),
            _ => None,
        }
    }

    pub fn sub(&self, other: &Self) -> Option<Self> {
        if (matches!(self, Constant::Rational(_)) || matches!(other, Constant::Rational(_)))
            && let (Some(left), Some(right)) = (self.as_rational(), other.as_rational())
        {
            return Some(Constant::rational(left.sub(&right)));
        }
        if let (Some(left), Some(right)) = (self.complex_value(), other.complex_value())
            && (matches!(self, Constant::Complex(_)) || matches!(other, Constant::Complex(_)))
        {
            let value = match "sub" {
                "add" => left + right,
                "sub" => left - right,
                "mul" => left * right,
                "div" => {
                    if right.norm_sqr() == 0.0 {
                        return None;
                    }
                    left / right
                }
                _ => unreachable!(),
            };
            return Self::complex_result(value, self.complex_exact(other));
        }

        match (self, other) {
            (Constant::Real(a), Constant::Real(b)) => a.sub(*b).map(Constant::Real),
            (Constant::Vector(a), Constant::Vector(b)) if a.len() == b.len() => a
                .iter()
                .zip(b)
                .map(|(a, b)| Real::new(a.get() - b.get()))
                .collect::<Option<Vec<_>>>()
                .map(Constant::Vector),
            (Constant::Matrix(a), Constant::Matrix(b)) => a.sub(b).map(Constant::Matrix),
            (Constant::Rational(a), Constant::Real(b)) => a
                .to_f64()
                .and_then(Real::approximate)
                .and_then(|a| a.sub(*b))
                .map(Constant::Real),
            (Constant::Real(a), Constant::Rational(b)) => b
                .to_f64()
                .and_then(Real::approximate)
                .and_then(|b| a.sub(b))
                .map(Constant::Real),
            _ => None,
        }
    }

    pub fn mul(&self, other: &Self) -> Option<Self> {
        if (matches!(self, Constant::Rational(_)) || matches!(other, Constant::Rational(_)))
            && let (Some(left), Some(right)) = (self.as_rational(), other.as_rational())
        {
            return Some(Constant::rational(left.mul(&right)));
        }
        if let (Some(left), Some(right)) = (self.complex_value(), other.complex_value())
            && (matches!(self, Constant::Complex(_)) || matches!(other, Constant::Complex(_)))
        {
            let value = match "mul" {
                "add" => left + right,
                "sub" => left - right,
                "mul" => left * right,
                "div" => {
                    if right.norm_sqr() == 0.0 {
                        return None;
                    }
                    left / right
                }
                _ => unreachable!(),
            };
            return Self::complex_result(value, self.complex_exact(other));
        }

        match (self, other) {
            (Constant::Real(a), Constant::Real(b)) => a.mul(*b).map(Constant::Real),
            (Constant::Real(a), Constant::Vector(b)) => b
                .iter()
                .map(|value| Real::new(a.get() * value.get()))
                .collect::<Option<Vec<_>>>()
                .map(Constant::Vector),
            (Constant::Vector(a), Constant::Real(b)) => a
                .iter()
                .map(|value| Real::new(b.get() * value.get()))
                .collect::<Option<Vec<_>>>()
                .map(Constant::Vector),
            (Constant::Real(a), Constant::Matrix(b)) => b.scale(a.get()).map(Constant::Matrix),
            (Constant::Matrix(a), Constant::Real(b)) => a.scale(b.get()).map(Constant::Matrix),
            (Constant::Vector(a), Constant::Vector(b)) if a.len() == b.len() => {
                let mut sum = 0.0;
                for (a, b) in a.iter().zip(b) {
                    sum += a.get() * b.get();
                }
                Constant::real(sum)
            }
            (Constant::Matrix(a), Constant::Matrix(b)) => a.matmul(b).map(Constant::Matrix),
            (Constant::Matrix(a), Constant::Vector(b)) => a.mul_vector(b).map(Constant::Vector),
            (Constant::Vector(a), Constant::Matrix(b)) => {
                // Row vector times matrix.
                if a.len() != b.rows() {
                    return None;
                }
                let mut result = Vec::with_capacity(b.cols());
                for col in 0..b.cols() {
                    let mut sum = 0.0;
                    for (row, value) in a.iter().enumerate() {
                        sum += value.get() * b.get(row, col).get();
                    }
                    result.push(Real::new(sum)?);
                }
                Some(Constant::Vector(result))
            }
            (Constant::Rational(a), Constant::Real(b)) => a
                .to_f64()
                .and_then(Real::approximate)
                .and_then(|a| a.mul(*b))
                .map(Constant::Real),
            (Constant::Real(a), Constant::Rational(b)) => b
                .to_f64()
                .and_then(Real::approximate)
                .and_then(|b| a.mul(b))
                .map(Constant::Real),
            _ => None,
        }
    }

    pub fn div(&self, other: &Self) -> Option<Self> {
        if let (Some(left), Some(right)) = (self.as_rational(), other.as_rational()) {
            return left.div(&right).map(Constant::rational);
        }
        if let (Some(left), Some(right)) = (self.complex_value(), other.complex_value())
            && (matches!(self, Constant::Complex(_)) || matches!(other, Constant::Complex(_)))
        {
            let value = match "div" {
                "add" => left + right,
                "sub" => left - right,
                "mul" => left * right,
                "div" => {
                    if right.norm_sqr() == 0.0 {
                        return None;
                    }
                    left / right
                }
                _ => unreachable!(),
            };
            return Self::complex_result(value, self.complex_exact(other));
        }

        match (self, other) {
            (Constant::Real(a), Constant::Real(b)) => a.div(*b).map(Constant::Real),
            (Constant::Vector(a), Constant::Real(b)) if b.get() != 0.0 => a
                .iter()
                .map(|value| Real::new(value.get() / b.get()))
                .collect::<Option<Vec<_>>>()
                .map(Constant::Vector),
            (Constant::Matrix(a), Constant::Real(b)) if b.get() != 0.0 => {
                a.scale(1.0 / b.get()).map(Constant::Matrix)
            }
            (Constant::Rational(a), Constant::Real(b)) => a
                .to_f64()
                .and_then(Real::approximate)
                .and_then(|a| a.div(*b))
                .map(Constant::Real),
            (Constant::Real(a), Constant::Rational(b)) => b
                .to_f64()
                .and_then(Real::approximate)
                .and_then(|b| a.div(b))
                .map(Constant::Real),
            _ => None,
        }
    }

    pub fn pow(&self, other: &Self) -> Option<Self> {
        if self.scalar_f64() == Some(0.0) && other.scalar_f64() == Some(0.0) {
            return None;
        }
        if (matches!(self, Constant::Rational(_)) || matches!(other, Constant::Rational(_)))
            && let (Some(base), Some(exponent)) = (self.as_rational(), other.as_rational())
            && exponent.is_integer()
            && let Some(exponent) = exponent.to_f64().and_then(|value| value.to_i64())
        {
            return base.pow_i64(exponent).map(Constant::rational);
        }
        if let (Some(left), Some(right)) = (self.complex_value(), other.complex_value())
            && (matches!(self, Constant::Complex(_)) || matches!(other, Constant::Complex(_)))
        {
            return Self::complex_result(left.powc(right), self.complex_exact(other));
        }

        match (self, other) {
            (Constant::Real(a), Constant::Real(b)) => a.pow(*b).map(Constant::Real).or_else(|| {
                if a.get() < 0.0 && b.get().fract() != 0.0 {
                    Self::complex_result(
                        num_complex::Complex64::new(a.get(), 0.0)
                            .powc(num_complex::Complex64::new(b.get(), 0.0)),
                        self.complex_exact(other),
                    )
                } else {
                    None
                }
            }),
            (Constant::Vector(a), Constant::Real(b)) => a
                .iter()
                .map(|value| Real::new(value.get().powf(b.get())))
                .collect::<Option<Vec<_>>>()
                .map(Constant::Vector),
            (Constant::Matrix(a), Constant::Real(b)) => {
                if b.get().fract() != 0.0 {
                    return None;
                }
                let exponent = b.get();
                if exponent < 0.0 || exponent > i64::MAX as f64 {
                    return None;
                }
                a.pow(exponent as i64).map(Constant::Matrix)
            }
            (Constant::Rational(a), Constant::Real(b)) => {
                let base = a.to_f64();
                let value = base
                    .and_then(Real::approximate)
                    .and_then(|a| a.pow(*b))
                    .map(Constant::Real);
                value.or_else(|| {
                    let base = base?;
                    if base < 0.0 && b.get().fract() != 0.0 {
                        Self::complex_result(
                            num_complex::Complex64::new(base, 0.0)
                                .powc(num_complex::Complex64::new(b.get(), 0.0)),
                            self.complex_exact(other),
                        )
                    } else {
                        None
                    }
                })
            }
            (Constant::Real(a), Constant::Rational(b)) => {
                let exponent = b.to_f64();
                let value = exponent
                    .and_then(Real::approximate)
                    .and_then(|b| a.pow(b))
                    .map(Constant::Real);
                value.or_else(|| {
                    let exponent = exponent?;
                    if a.get() < 0.0 && !b.is_integer() {
                        Self::complex_result(
                            num_complex::Complex64::new(a.get(), 0.0)
                                .powc(num_complex::Complex64::new(exponent, 0.0)),
                            self.complex_exact(other),
                        )
                    } else {
                        None
                    }
                })
            }
            _ => None,
        }
    }

    pub fn neg(&self) -> Option<Self> {
        match self {
            Constant::Real(value) => value.neg().map(Constant::Real),
            Constant::Rational(value) => Some(Constant::rational(value.neg())),
            Constant::Complex(value) => {
                Self::complex_result(-value.as_complex64(), value.is_exact())
            }
            _ => self.map_reals(|value| Some(-value)),
        }
    }

    pub fn norm(&self) -> Option<Real> {
        match self {
            Constant::Real(value) => Real::new(value.get().abs()),
            Constant::Rational(value) => value.to_f64().and_then(|value| Real::new(value.abs())),
            Constant::Complex(value) => Real::new(value.as_complex64().norm()),
            Constant::Vector(values) => Real::new(
                values
                    .iter()
                    .map(|value| value.get() * value.get())
                    .sum::<f64>()
                    .sqrt(),
            ),
            Constant::Matrix(matrix) => Real::new(
                matrix
                    .data()
                    .iter()
                    .map(|value| value.get() * value.get())
                    .sum::<f64>()
                    .sqrt(),
            ),
        }
    }
}

impl fmt::Display for Constant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Constant::Real(value) => write!(f, "{value}"),
            Constant::Rational(value) => write!(f, "{value}"),
            Constant::Complex(value) => write!(f, "{value}"),
            Constant::Vector(values) => {
                f.write_str("[")?;
                for (index, value) in values.iter().enumerate() {
                    if index > 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{value}")?;
                }
                f.write_str("]")
            }
            Constant::Matrix(matrix) => write!(f, "{matrix}"),
        }
    }
}

impl FromStr for Constant {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let s = s.trim();
        if s.starts_with('[') && s.ends_with(']') {
            let inner = &s[1..s.len() - 1];
            let parts = split_top_level(inner)?;
            if parts.is_empty() {
                return Ok(Constant::Vector(Vec::new()));
            }

            let values = parts
                .iter()
                .map(|part| part.parse::<Constant>())
                .collect::<Result<Vec<_>, _>>()?;

            if values
                .iter()
                .all(|value| matches!(value, Constant::Real(_)))
            {
                return Ok(Constant::Vector(
                    values
                        .into_iter()
                        .map(|value| match value {
                            Constant::Real(value) => value,
                            _ => unreachable!(),
                        })
                        .collect(),
                ));
            }

            if values
                .iter()
                .all(|value| matches!(value, Constant::Vector(_)))
            {
                let rows = values
                    .into_iter()
                    .map(|value| match value {
                        Constant::Vector(row) => row,
                        _ => unreachable!(),
                    })
                    .collect::<Vec<_>>();
                if let Some(matrix) = Matrix::from_rows(rows) {
                    return Ok(Constant::Matrix(matrix));
                }
                return Err("matrix rows have different lengths".to_string());
            }

            return Err("nested constants must be a vector or a matrix".to_string());
        }

        if s.contains('/') {
            return s.parse::<Rational>().map(Constant::rational);
        }
        s.parse::<Real>().map(Constant::Real)
    }
}

fn split_top_level(inner: &str) -> Result<Vec<String>, String> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    for (index, ch) in inner.char_indices() {
        match ch {
            '[' => depth += 1,
            ']' => {
                depth = depth
                    .checked_sub(1)
                    .ok_or_else(|| "unmatched `]` in constant".to_string())?;
            }
            ',' if depth == 0 => {
                let part = inner[start..index].trim();
                if part.is_empty() {
                    return Err("empty element in constant list".to_string());
                }
                parts.push(part.to_string());
                start = index + 1;
            }
            _ => {}
        }
    }
    if depth != 0 {
        return Err("unmatched `[` in constant".to_string());
    }
    let last = inner[start..].trim();
    if !last.is_empty() {
        parts.push(last.to_string());
    }
    Ok(parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[allow(clippy::approx_constant)]
    fn real_display() {
        assert_eq!(Real::new(2.0).unwrap().to_string(), "2");
        assert_eq!(Real::new(3.14).unwrap().to_string(), "3.14");
        assert_eq!(Real::new(0.1 + 0.2).unwrap().to_string(), "0.3");
        assert_eq!(Real::new(-0.0).unwrap().to_string(), "0");
    }

    #[test]
    fn matrices_multiply() {
        let a: Constant = "[[1, 2], [3, 4]]".parse().unwrap();
        let b: Constant = "[[5, 6], [7, 8]]".parse().unwrap();
        assert_eq!(a.mul(&b).unwrap().to_string(), "[19, 22; 43, 50]");
    }

    #[test]
    fn vectors_and_matrices_round_trip() {
        for text in ["[1, 2, 3]", "[]"] {
            let value: Constant = text.parse().unwrap();
            assert_eq!(value.to_string(), text);
        }
        let matrix: Constant = "[[1, 2], [3, 4]]".parse().unwrap();
        assert_eq!(matrix.to_string(), "[1, 2; 3, 4]");
    }
}
