//! 关键帧里的小算式：四则、括号、比较不要，只有 math.* 常用函数和 query.anim_time。

#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    Num(f64),
    Time,
    Neg(Box<Expr>),
    Two(u8, Box<Expr>, Box<Expr>),
    Call(Fun, Vec<Expr>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fun {
    Sin,
    Cos,
    Abs,
    Sqrt,
    Floor,
    Ceil,
    Round,
    Min,
    Max,
    Pow,
    Mod,
    Clamp,
    Lerp,
}

impl Expr {
    pub fn parse(s: &str) -> Option<Self> {
        let s: Vec<u8> = s.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b';').map(|c| c.to_ascii_lowercase()).collect();
        let mut p = Parser(&s, 0);
        let e = p.sum()?;
        (p.1 == s.len()).then_some(e)
    }

    pub fn fixed(&self) -> Option<f64> {
        if let Self::Num(n) = self { Some(*n) } else { None }
    }

    /// time：动作放到第几秒。
    pub fn eval(&self, time: f64) -> f64 {
        match self {
            Self::Num(n) => *n,
            Self::Time => time,
            Self::Neg(a) => -a.eval(time),
            Self::Two(op, a, b) => {
                let (a, b) = (a.eval(time), b.eval(time));
                match op {
                    b'+' => a + b,
                    b'-' => a - b,
                    b'*' => a * b,
                    b'/' if b != 0.0 => a / b,
                    b'%' if b != 0.0 => a % b,
                    _ => a,
                }
            }
            Self::Call(f, v) => {
                let a = |i: usize| v.get(i).map_or(0.0, |e| e.eval(time));
                match f {
                    Fun::Sin => a(0).to_radians().sin(),
                    Fun::Cos => a(0).to_radians().cos(),
                    Fun::Abs => a(0).abs(),
                    Fun::Sqrt => a(0).sqrt(),
                    Fun::Floor => a(0).floor(),
                    Fun::Ceil => a(0).ceil(),
                    Fun::Round => a(0).round(),
                    Fun::Min => a(0).min(a(1)),
                    Fun::Max => a(0).max(a(1)),
                    Fun::Pow => a(0).powf(a(1)),
                    Fun::Mod => a(0) % a(1),
                    Fun::Clamp => a(0).max(a(1)).min(a(2)),
                    Fun::Lerp => a(0) + (a(1) - a(0)) * a(2),
                }
            }
        }
    }
}

struct Parser<'a>(&'a [u8], usize);

impl Parser<'_> {
    fn peek(&self) -> u8 {
        self.0.get(self.1).copied().unwrap_or(0)
    }
    fn eat(&mut self, c: u8) -> bool {
        let y = self.peek() == c;
        self.1 += y as usize;
        y
    }
    fn chain(&mut self, ops: &[u8], next: fn(&mut Self) -> Option<Expr>) -> Option<Expr> {
        let mut a = next(self)?;
        while ops.contains(&self.peek()) {
            let op = self.peek();
            self.1 += 1;
            let b = next(self)?;
            a = match (a.fixed(), b.fixed()) {
                (Some(_), Some(_)) => Expr::Num(Expr::Two(op, Box::new(a), Box::new(b)).eval(0.0)),
                _ => Expr::Two(op, Box::new(a), Box::new(b)),
            };
        }
        Some(a)
    }
    fn sum(&mut self) -> Option<Expr> {
        self.chain(b"+-", |p| p.chain(b"*/%", Self::unit))
    }
    fn unit(&mut self) -> Option<Expr> {
        if self.eat(b'-') {
            let e = self.unit()?;
            return Some(e.fixed().map_or_else(|| Expr::Neg(Box::new(e.clone())), |n| Expr::Num(-n)));
        }
        if self.eat(b'(') {
            let e = self.sum()?;
            return self.eat(b')').then_some(e);
        }
        let from = self.1;
        if self.peek().is_ascii_digit() || self.peek() == b'.' {
            while self.peek().is_ascii_digit() || self.peek() == b'.' || (self.peek() == b'e') || (self.1 > from && self.0[self.1 - 1] == b'e' && self.peek() == b'-') {
                self.1 += 1;
            }
            return std::str::from_utf8(&self.0[from..self.1]).ok()?.parse().ok().map(Expr::Num);
        }
        while self.peek().is_ascii_alphanumeric() || matches!(self.peek(), b'.' | b'_') {
            self.1 += 1;
        }
        let name = std::str::from_utf8(&self.0[from..self.1]).ok()?;
        let f = match name {
            "query.anim_time" | "q.anim_time" => return Some(Expr::Time),
            "math.pi" => return Some(Expr::Num(std::f64::consts::PI)),
            "math.sin" => Fun::Sin,
            "math.cos" => Fun::Cos,
            "math.abs" => Fun::Abs,
            "math.sqrt" => Fun::Sqrt,
            "math.floor" => Fun::Floor,
            "math.ceil" => Fun::Ceil,
            "math.round" => Fun::Round,
            "math.min" => Fun::Min,
            "math.max" => Fun::Max,
            "math.pow" => Fun::Pow,
            "math.mod" => Fun::Mod,
            "math.clamp" => Fun::Clamp,
            "math.lerp" => Fun::Lerp,
            _ => return None,
        };
        if !self.eat(b'(') {
            return None;
        }
        let mut v = vec![self.sum()?];
        while self.eat(b',') {
            v.push(self.sum()?);
        }
        self.eat(b')').then_some(Expr::Call(f, v))
    }
}
