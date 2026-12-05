//! Safe sandboxed expression evaluator for `logic.router` / `logic.condition`
//! and Mustache-style template renderer (`{{node.field}}`) for `logic.transform` and node configs.
//!
//! Zero shell or JavaScript evaluation; strictly bounded AST depth and operation budget.
//! Secret placeholders (`{{secret.NAME}}`) are intentionally left intact during general templating
//! so secrets are resolved only at the final secret-aware boundary.

use serde_json::{Map, Value};
use std::collections::BTreeMap;
use thiserror::Error;

const MAX_DEPTH: usize = 32;
const MAX_OPS: usize = 2_000;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ExprError {
    #[error("expression parse error at position {pos}: {message}")]
    Parse { pos: usize, message: String },

    #[error("expression evaluation error: {0}")]
    Eval(String),
}

// ---------------------------------------------------------------------------
// Tokenizer
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
enum TokenKind {
    Ident(String),
    Str(String),
    Num(f64),
    Bool(bool),
    Null,
    LParen,
    RParen,
    LBracket,
    RBracket,
    Dot,
    Comma,
    Arrow, // =>
    And,   // &&
    Or,    // ||
    Not,   // !
    Eq,    // ==
    Ne,    // !=
    Lt,    // <
    Le,    // <=
    Gt,    // >
    Ge,    // >=
    In,
    Contains,
    Minus,
    Eof,
}

#[derive(Debug, Clone)]
struct Token {
    kind: TokenKind,
    pos: usize,
}

fn tokenize(input: &str) -> Result<Vec<Token>, ExprError> {
    let bytes = input.as_bytes();
    let mut i = 0usize;
    let mut tokens = Vec::new();
    while i < bytes.len() {
        let ch = bytes[i] as char;
        if ch.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        let start = i;
        match ch {
            '(' => {
                tokens.push(Token { kind: TokenKind::LParen, pos: start });
                i += 1;
            }
            ')' => {
                tokens.push(Token { kind: TokenKind::RParen, pos: start });
                i += 1;
            }
            '[' => {
                tokens.push(Token { kind: TokenKind::LBracket, pos: start });
                i += 1;
            }
            ']' => {
                tokens.push(Token { kind: TokenKind::RBracket, pos: start });
                i += 1;
            }
            '.' => {
                tokens.push(Token { kind: TokenKind::Dot, pos: start });
                i += 1;
            }
            ',' => {
                tokens.push(Token { kind: TokenKind::Comma, pos: start });
                i += 1;
            }
            '-' => {
                tokens.push(Token { kind: TokenKind::Minus, pos: start });
                i += 1;
            }
            '&' if bytes.get(i + 1) == Some(&b'&') => {
                tokens.push(Token { kind: TokenKind::And, pos: start });
                i += 2;
            }
            '|' if bytes.get(i + 1) == Some(&b'|') => {
                tokens.push(Token { kind: TokenKind::Or, pos: start });
                i += 2;
            }
            '=' if bytes.get(i + 1) == Some(&b'=') => {
                tokens.push(Token { kind: TokenKind::Eq, pos: start });
                i += 2;
            }
            '=' if bytes.get(i + 1) == Some(&b'>') => {
                tokens.push(Token { kind: TokenKind::Arrow, pos: start });
                i += 2;
            }
            '!' if bytes.get(i + 1) == Some(&b'=') => {
                tokens.push(Token { kind: TokenKind::Ne, pos: start });
                i += 2;
            }
            '!' => {
                tokens.push(Token { kind: TokenKind::Not, pos: start });
                i += 1;
            }
            '<' if bytes.get(i + 1) == Some(&b'=') => {
                tokens.push(Token { kind: TokenKind::Le, pos: start });
                i += 2;
            }
            '<' => {
                tokens.push(Token { kind: TokenKind::Lt, pos: start });
                i += 1;
            }
            '>' if bytes.get(i + 1) == Some(&b'=') => {
                tokens.push(Token { kind: TokenKind::Ge, pos: start });
                i += 2;
            }
            '>' => {
                tokens.push(Token { kind: TokenKind::Gt, pos: start });
                i += 1;
            }
            '\'' | '"' => {
                let quote = ch;
                i += 1;
                let mut out = String::new();
                let mut closed = false;
                while i < bytes.len() {
                    let c = input[i..].chars().next().unwrap_or('\0');
                    i += c.len_utf8();
                    if c == '\\' && i < bytes.len() {
                        let esc = input[i..].chars().next().unwrap_or('\0');
                        i += esc.len_utf8();
                        match esc {
                            'n' => out.push('\n'),
                            'r' => out.push('\r'),
                            't' => out.push('\t'),
                            '\\' => out.push('\\'),
                            '\'' => out.push('\''),
                            '"' => out.push('"'),
                            other => out.push(other),
                        }
                        continue;
                    }
                    if c == quote {
                        closed = true;
                        break;
                    }
                    out.push(c);
                }
                if !closed {
                    return Err(ExprError::Parse {
                        pos: start,
                        message: "Unterminated string literal".to_string(),
                    });
                }
                tokens.push(Token { kind: TokenKind::Str(out), pos: start });
            }
            c if c.is_ascii_digit() => {
                let mut end = i;
                let mut saw_dot = false;
                while end < bytes.len() {
                    let b = bytes[end] as char;
                    if b.is_ascii_digit() {
                        end += 1;
                    } else if b == '.' && !saw_dot && bytes.get(end + 1).is_some_and(u8::is_ascii_digit) {
                        saw_dot = true;
                        end += 1;
                    } else {
                        break;
                    }
                }
                let raw = &input[i..end];
                let num: f64 = raw.parse().map_err(|_| ExprError::Parse {
                    pos: start,
                    message: format!("Invalid number '{raw}'"),
                })?;
                tokens.push(Token { kind: TokenKind::Num(num), pos: start });
                i = end;
            }
            c if c.is_ascii_alphabetic() || c == '_' => {
                let mut end = i;
                while end < bytes.len() {
                    let b = bytes[end] as char;
                    if b.is_ascii_alphanumeric() || b == '_' || b == '-' {
                        // Allow hyphens only if not followed by whitespace/num? Keep strict identifiers:
                        if b == '-' {
                            break;
                        }
                        end += 1;
                    } else {
                        break;
                    }
                }
                let ident = &input[i..end];
                let kind = match ident {
                    "true" => TokenKind::Bool(true),
                    "false" => TokenKind::Bool(false),
                    "null" => TokenKind::Null,
                    "in" => TokenKind::In,
                    "contains" => TokenKind::Contains,
                    _ => TokenKind::Ident(ident.to_string()),
                };
                tokens.push(Token { kind, pos: start });
                i = end;
            }
            other => {
                return Err(ExprError::Parse {
                    pos: start,
                    message: format!("Unexpected character '{other}'"),
                });
            }
        }
    }
    tokens.push(Token { kind: TokenKind::Eof, pos: input.len() });
    Ok(tokens)
}

// ---------------------------------------------------------------------------
// AST & recursive-descent parser
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
enum Expr {
    Literal(Value),
    Array(Vec<Expr>),
    Ident(String),
    Not(Box<Expr>),
    Neg(Box<Expr>),
    Binary { op: BinOp, left: Box<Expr>, right: Box<Expr> },
    Field { target: Box<Expr>, field: String },
    Index { target: Box<Expr>, index: Box<Expr> },
    Call { name: String, args: Vec<Expr> },
    ArrayPredicate { target: Box<Expr>, all: bool, param: String, body: Box<Expr> },
}

#[derive(Debug, Clone, Copy)]
enum BinOp {
    Or,
    And,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    In,
    Contains,
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    depth: usize,
}

impl Parser {
    fn peek(&self) -> &Token {
        self.tokens.get(self.pos).unwrap_or_else(|| self.tokens.last().expect("eof"))
    }

    fn advance(&mut self) -> Token {
        let tok = self.peek().clone();
        if self.pos + 1 < self.tokens.len() {
            self.pos += 1;
        }
        tok
    }

    fn enter(&mut self) -> Result<(), ExprError> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(ExprError::Parse {
                pos: self.peek().pos,
                message: "Expression exceeds maximum nesting depth".to_string(),
            });
        }
        Ok(())
    }

    fn leave(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }

    fn parse_expr(&mut self) -> Result<Expr, ExprError> {
        self.enter()?;
        let res = self.parse_or();
        self.leave();
        res
    }

    fn parse_or(&mut self) -> Result<Expr, ExprError> {
        let mut left = self.parse_and()?;
        while self.peek().kind == TokenKind::Or {
            self.advance();
            let right = self.parse_and()?;
            left = Expr::Binary { op: BinOp::Or, left: Box::new(left), right: Box::new(right) };
        }
        Ok(left)
    }

    fn parse_and(&mut self) -> Result<Expr, ExprError> {
        let mut left = self.parse_cmp()?;
        while self.peek().kind == TokenKind::And {
            self.advance();
            let right = self.parse_cmp()?;
            left = Expr::Binary { op: BinOp::And, left: Box::new(left), right: Box::new(right) };
        }
        Ok(left)
    }

    fn parse_cmp(&mut self) -> Result<Expr, ExprError> {
        let mut left = self.parse_unary()?;
        loop {
            let op = match self.peek().kind {
                TokenKind::Eq => BinOp::Eq,
                TokenKind::Ne => BinOp::Ne,
                TokenKind::Lt => BinOp::Lt,
                TokenKind::Le => BinOp::Le,
                TokenKind::Gt => BinOp::Gt,
                TokenKind::Ge => BinOp::Ge,
                TokenKind::In => BinOp::In,
                TokenKind::Contains => BinOp::Contains,
                _ => break,
            };
            self.advance();
            let right = self.parse_unary()?;
            left = Expr::Binary { op, left: Box::new(left), right: Box::new(right) };
        }
        Ok(left)
    }

    fn parse_unary(&mut self) -> Result<Expr, ExprError> {
        match self.peek().kind {
            TokenKind::Not => {
                self.advance();
                Ok(Expr::Not(Box::new(self.parse_unary()?)))
            }
            TokenKind::Minus => {
                self.advance();
                Ok(Expr::Neg(Box::new(self.parse_unary()?)))
            }
            _ => self.parse_postfix(),
        }
    }

    fn parse_postfix(&mut self) -> Result<Expr, ExprError> {
        let mut expr = self.parse_primary()?;
        loop {
            match self.peek().kind {
                TokenKind::Dot => {
                    self.advance();
                    let field_tok = self.advance();
                    let TokenKind::Ident(field) = field_tok.kind else {
                        return Err(ExprError::Parse {
                            pos: field_tok.pos,
                            message: "Expected property or method name after '.'".to_string(),
                        });
                    };
                    if self.peek().kind == TokenKind::LParen && (field == "any" || field == "all") {
                        self.advance(); // (
                        let param_tok = self.advance();
                        let TokenKind::Ident(param) = param_tok.kind else {
                            return Err(ExprError::Parse {
                                pos: param_tok.pos,
                                message: "Expected lambda parameter identifier".to_string(),
                            });
                        };
                        let arrow = self.advance();
                        if arrow.kind != TokenKind::Arrow {
                            return Err(ExprError::Parse {
                                pos: arrow.pos,
                                message: "Expected '=>' in array predicate".to_string(),
                            });
                        }
                        let body = self.parse_expr()?;
                        let close = self.advance();
                        if close.kind != TokenKind::RParen {
                            return Err(ExprError::Parse {
                                pos: close.pos,
                                message: "Expected ')' after array predicate".to_string(),
                            });
                        }
                        expr = Expr::ArrayPredicate {
                            target: Box::new(expr),
                            all: field == "all",
                            param,
                            body: Box::new(body),
                        };
                    } else {
                        expr = Expr::Field { target: Box::new(expr), field };
                    }
                }
                TokenKind::LBracket => {
                    self.advance();
                    let index = self.parse_expr()?;
                    let close = self.advance();
                    if close.kind != TokenKind::RBracket {
                        return Err(ExprError::Parse {
                            pos: close.pos,
                            message: "Expected ']'".to_string(),
                        });
                    }
                    expr = Expr::Index { target: Box::new(expr), index: Box::new(index) };
                }
                _ => break,
            }
        }
        Ok(expr)
    }

    fn parse_primary(&mut self) -> Result<Expr, ExprError> {
        let tok = self.advance();
        match tok.kind {
            TokenKind::Bool(b) => Ok(Expr::Literal(Value::Bool(b))),
            TokenKind::Null => Ok(Expr::Literal(Value::Null)),
            TokenKind::Str(s) => Ok(Expr::Literal(Value::String(s))),
            TokenKind::Num(n) => {
                let num = serde_json::Number::from_f64(n).ok_or_else(|| ExprError::Parse {
                    pos: tok.pos,
                    message: "Non-finite number".to_string(),
                })?;
                Ok(Expr::Literal(Value::Number(num)))
            }
            TokenKind::Ident(name) => {
                if self.peek().kind == TokenKind::LParen {
                    self.advance();
                    let mut args = Vec::new();
                    if self.peek().kind != TokenKind::RParen {
                        loop {
                            args.push(self.parse_expr()?);
                            if self.peek().kind == TokenKind::Comma {
                                self.advance();
                            } else {
                                break;
                            }
                        }
                    }
                    let close = self.advance();
                    if close.kind != TokenKind::RParen {
                        return Err(ExprError::Parse {
                            pos: close.pos,
                            message: format!("Expected ')' after arguments to '{name}'"),
                        });
                    }
                    Ok(Expr::Call { name, args })
                } else {
                    Ok(Expr::Ident(name))
                }
            }
            TokenKind::LParen => {
                let inner = self.parse_expr()?;
                let close = self.advance();
                if close.kind != TokenKind::RParen {
                    return Err(ExprError::Parse {
                        pos: close.pos,
                        message: "Expected ')'".to_string(),
                    });
                }
                Ok(inner)
            }
            TokenKind::LBracket => {
                let mut items = Vec::new();
                if self.peek().kind != TokenKind::RBracket {
                    loop {
                        items.push(self.parse_expr()?);
                        if self.peek().kind == TokenKind::Comma {
                            self.advance();
                        } else {
                            break;
                        }
                    }
                }
                let close = self.advance();
                if close.kind != TokenKind::RBracket {
                    return Err(ExprError::Parse {
                        pos: close.pos,
                        message: "Expected ']'".to_string(),
                    });
                }
                Ok(Expr::Array(items))
            }
            _ => Err(ExprError::Parse {
                pos: tok.pos,
                message: "Expected expression".to_string(),
            }),
        }
    }
}

// ---------------------------------------------------------------------------
// Evaluator
// ---------------------------------------------------------------------------

struct Evaluator<'a> {
    root: &'a Value,
    locals: BTreeMap<String, Value>,
    ops: usize,
}

impl<'a> Evaluator<'a> {
    fn tick(&mut self) -> Result<(), ExprError> {
        self.ops += 1;
        if self.ops > MAX_OPS {
            return Err(ExprError::Eval(
                "Expression exceeded evaluation operation limit".to_string(),
            ));
        }
        Ok(())
    }

    fn eval(&mut self, expr: &Expr) -> Result<Value, ExprError> {
        self.tick()?;
        match expr {
            Expr::Literal(v) => Ok(v.clone()),
            Expr::Array(items) => {
                let mut out = Vec::with_capacity(items.len());
                for item in items {
                    out.push(self.eval(item)?);
                }
                Ok(Value::Array(out))
            }
            Expr::Ident(name) => {
                if let Some(local) = self.locals.get(name) {
                    return Ok(local.clone());
                }
                Ok(self.root.get(name).cloned().unwrap_or(Value::Null))
            }
            Expr::Not(inner) => Ok(Value::Bool(!is_truthy(&self.eval(inner)?))),
            Expr::Neg(inner) => {
                let v = self.eval(inner)?;
                let n = v
                    .as_f64()
                    .ok_or_else(|| ExprError::Eval("Unary '-' requires a numeric operand".to_string()))?;
                Ok(serde_json::Number::from_f64(-n)
                    .map(Value::Number)
                    .unwrap_or(Value::Null))
            }
            Expr::Field { target, field } => {
                let base = self.eval(target)?;
                Ok(base.get(field).cloned().unwrap_or(Value::Null))
            }
            Expr::Index { target, index } => {
                let base = self.eval(target)?;
                let idx = self.eval(index)?;
                if let Some(arr) = base.as_array()
                    && let Some(i) = idx.as_u64()
                {
                    return Ok(arr.get(i as usize).cloned().unwrap_or(Value::Null));
                }
                if let Some(obj) = base.as_object()
                    && let Some(k) = idx.as_str()
                {
                    return Ok(obj.get(k).cloned().unwrap_or(Value::Null));
                }
                Ok(Value::Null)
            }
            Expr::Binary { op, left, right } => self.eval_binary(*op, left, right),
            Expr::Call { name, args } => self.eval_call(name, args),
            Expr::ArrayPredicate { target, all, param, body } => {
                let base = self.eval(target)?;
                let Some(arr) = base.as_array() else {
                    return Ok(Value::Bool(false));
                };
                if arr.is_empty() {
                    return Ok(Value::Bool(*all));
                }
                let prev = self.locals.get(param).cloned();
                let mut result = *all;
                for item in arr {
                    self.locals.insert(param.clone(), item.clone());
                    let matched = is_truthy(&self.eval(body)?);
                    if *all && !matched {
                        result = false;
                        break;
                    }
                    if !*all && matched {
                        result = true;
                        break;
                    }
                }
                match prev {
                    Some(v) => {
                        self.locals.insert(param.clone(), v);
                    }
                    None => {
                        self.locals.remove(param);
                    }
                }
                Ok(Value::Bool(result))
            }
        }
    }

    fn eval_binary(&mut self, op: BinOp, left: &Expr, right: &Expr) -> Result<Value, ExprError> {
        match op {
            BinOp::Or => {
                let l = self.eval(left)?;
                if is_truthy(&l) {
                    return Ok(Value::Bool(true));
                }
                Ok(Value::Bool(is_truthy(&self.eval(right)?)))
            }
            BinOp::And => {
                let l = self.eval(left)?;
                if !is_truthy(&l) {
                    return Ok(Value::Bool(false));
                }
                Ok(Value::Bool(is_truthy(&self.eval(right)?)))
            }
            BinOp::Eq => Ok(Value::Bool(self.eval(left)? == self.eval(right)?)),
            BinOp::Ne => Ok(Value::Bool(self.eval(left)? != self.eval(right)?)),
            BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                let l = self.eval(left)?;
                let r = self.eval(right)?;
                let cmp = compare_values(&l, &r)?;
                let ok = match op {
                    BinOp::Lt => cmp < 0,
                    BinOp::Le => cmp <= 0,
                    BinOp::Gt => cmp > 0,
                    BinOp::Ge => cmp >= 0,
                    _ => false,
                };
                Ok(Value::Bool(ok))
            }
            BinOp::In => {
                let needle = self.eval(left)?;
                let haystack = self.eval(right)?;
                Ok(Value::Bool(contains_value(&haystack, &needle)))
            }
            BinOp::Contains => {
                let haystack = self.eval(left)?;
                let needle = self.eval(right)?;
                Ok(Value::Bool(contains_value(&haystack, &needle)))
            }
        }
    }

    fn eval_call(&mut self, name: &str, args: &[Expr]) -> Result<Value, ExprError> {
        let mut vals = Vec::with_capacity(args.len());
        for a in args {
            vals.push(self.eval(a)?);
        }
        match name {
            "glob" => {
                if vals.len() != 2 {
                    return Err(ExprError::Eval("glob(path, pattern) takes 2 arguments".to_string()));
                }
                let path = vals[0].as_str().unwrap_or("");
                let pat = vals[1].as_str().unwrap_or("");
                Ok(Value::Bool(glob_match(pat, path)))
            }
            "len" => {
                if vals.len() != 1 {
                    return Err(ExprError::Eval("len(x) takes 1 argument".to_string()));
                }
                let n = match &vals[0] {
                    Value::Array(a) => a.len(),
                    Value::String(s) => s.chars().count(),
                    Value::Object(m) => m.len(),
                    _ => 0,
                };
                Ok(Value::Number(serde_json::Number::from(n)))
            }
            "starts_with" => {
                if vals.len() != 2 {
                    return Err(ExprError::Eval("starts_with(s, prefix) takes 2 arguments".to_string()));
                }
                Ok(Value::Bool(
                    vals[0]
                        .as_str()
                        .zip(vals[1].as_str())
                        .is_some_and(|(s, p)| s.starts_with(p)),
                ))
            }
            "ends_with" => {
                if vals.len() != 2 {
                    return Err(ExprError::Eval("ends_with(s, suffix) takes 2 arguments".to_string()));
                }
                Ok(Value::Bool(
                    vals[0]
                        .as_str()
                        .zip(vals[1].as_str())
                        .is_some_and(|(s, p)| s.ends_with(p)),
                ))
            }
            "lower" => {
                if vals.len() != 1 {
                    return Err(ExprError::Eval("lower(s) takes 1 argument".to_string()));
                }
                Ok(Value::String(
                    vals[0].as_str().unwrap_or("").to_ascii_lowercase(),
                ))
            }
            "upper" => {
                if vals.len() != 1 {
                    return Err(ExprError::Eval("upper(s) takes 1 argument".to_string()));
                }
                Ok(Value::String(
                    vals[0].as_str().unwrap_or("").to_ascii_uppercase(),
                ))
            }
            other => Err(ExprError::Eval(format!("Unknown function '{other}'"))),
        }
    }
}

fn is_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(m) => !m.is_empty(),
    }
}

fn compare_values(l: &Value, r: &Value) -> Result<i8, ExprError> {
    if let (Some(a), Some(b)) = (l.as_f64(), r.as_f64()) {
        return Ok(if a < b {
            -1
        } else if a > b {
            1
        } else {
            0
        });
    }
    if let (Some(a), Some(b)) = (l.as_str(), r.as_str()) {
        return Ok(match a.cmp(b) {
            std::cmp::Ordering::Less => -1,
            std::cmp::Ordering::Equal => 0,
            std::cmp::Ordering::Greater => 1,
        });
    }
    Err(ExprError::Eval(
        "Comparison requires two numbers or two strings".to_string(),
    ))
}

fn contains_value(haystack: &Value, needle: &Value) -> bool {
    match haystack {
        Value::Array(items) => items.iter().any(|item| item == needle),
        Value::String(s) => needle.as_str().is_some_and(|sub| s.contains(sub)),
        Value::Object(map) => needle.as_str().is_some_and(|k| map.contains_key(k)),
        _ => false,
    }
}

/// Segment-aware glob matching supporting `**`, `*`, and `?` over `/` paths.
pub fn glob_match(pattern: &str, path: &str) -> bool {
    let norm_path = path.replace('\\', "/");
    let norm_pat = pattern.replace('\\', "/");
    let pat_segs: Vec<&str> = norm_pat.split('/').collect();
    let path_segs: Vec<&str> = norm_path.split('/').collect();
    glob_segs(&pat_segs, &path_segs)
}

fn glob_segs(pat: &[&str], path: &[&str]) -> bool {
    if pat.is_empty() {
        return path.is_empty();
    }
    if pat[0] == "**" {
        if glob_segs(&pat[1..], path) {
            return true;
        }
        return !path.is_empty() && glob_segs(pat, &path[1..]);
    }
    if path.is_empty() {
        return false;
    }
    wildcard_match(pat[0], path[0]) && glob_segs(&pat[1..], &path[1..])
}

fn wildcard_match(pat: &str, text: &str) -> bool {
    let p: Vec<char> = pat.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star_pi, mut star_ti) = (None, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_pi = Some(pi);
            star_ti = ti;
            pi += 1;
        } else if let Some(sp) = star_pi {
            pi = sp + 1;
            star_ti += 1;
            ti = star_ti;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// Evaluates a boolean routing expression against `context` (a JSON object).
pub fn eval_bool(source: &str, context: &Value) -> Result<bool, ExprError> {
    let val = eval_expr(source, context)?;
    Ok(is_truthy(&val))
}

/// Evaluates an expression to a JSON [`Value`] against `context`.
pub fn eval_expr(source: &str, context: &Value) -> Result<Value, ExprError> {
    let tokens = tokenize(source)?;
    let mut parser = Parser { tokens, pos: 0, depth: 0 };
    let ast = parser.parse_expr()?;
    if parser.peek().kind != TokenKind::Eof {
        return Err(ExprError::Parse {
            pos: parser.peek().pos,
            message: "Unexpected trailing tokens in expression".to_string(),
        });
    }
    let mut evaluator = Evaluator { root: context, locals: BTreeMap::new(), ops: 0 };
    evaluator.eval(&ast)
}

// ---------------------------------------------------------------------------
// Mustache template rendering (preserves {{secret.*}} placeholders)
// ---------------------------------------------------------------------------

/// Resolves a dot-path (`trigger.number`, `agent_review.lgtm.summary`) inside `context`.
pub fn lookup_path<'a>(context: &'a Value, path: &str) -> Option<&'a Value> {
    let mut curr = context;
    for part in path.trim().split('.') {
        if part.is_empty() {
            return None;
        }
        curr = match curr {
            Value::Object(map) => map.get(part)?,
            Value::Array(arr) => {
                let idx: usize = part.parse().ok()?;
                arr.get(idx)?
            }
            _ => return None,
        };
    }
    Some(curr)
}

/// Renders `{{path.to.field}}` placeholders against `context`.
/// Leaves `{{secret.*}}` untouched so credentials are only resolved by the secret boundary.
pub fn render_template(template: &str, context: &Value) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else {
            out.push_str(&rest[start..]);
            return out;
        };
        let key = after[..end].trim();
        if key.starts_with("secret.") {
            out.push_str("{{");
            out.push_str(key);
            out.push_str("}}");
        } else if let Some(val) = lookup_path(context, key) {
            match val {
                Value::String(s) => out.push_str(s),
                Value::Null => {}
                other => out.push_str(&other.to_string()),
            }
        }
        rest = &after[end + 2..];
    }
    out.push_str(rest);
    out
}

/// Recursively renders string templates inside a JSON [`Value`].
/// When a string is an exact single placeholder `"{{path.to.val}}"` (and not `secret.*`),
/// preserves the native JSON type (array/object/number/bool) rather than stringifying it.
pub fn render_value_templates(value: &Value, context: &Value) -> Value {
    match value {
        Value::String(s) => {
            let trimmed = s.trim();
            if let Some(inner) = trimmed.strip_prefix("{{").and_then(|v| v.strip_suffix("}}"))
                && !inner.contains("{{")
                && !inner.contains("}}")
                && !inner.trim().starts_with("secret.")
                && let Some(found) = lookup_path(context, inner)
            {
                return found.clone();
            }
            Value::String(render_template(s, context))
        }
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|v| render_value_templates(v, context))
                .collect(),
        ),
        Value::Object(map) => {
            let mut next = Map::with_capacity(map.len());
            for (k, v) in map {
                next.insert(k.clone(), render_value_templates(v, context));
            }
            Value::Object(next)
        }
        _ => value.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn evaluates_pr_routing_expressions_with_glob_any_all_and_in() {
        let ctx = json!({
            "trigger": {
                "number": 142,
                "author": "alice",
                "files": ["crates/eliv-core/src/db.rs", "crates/eliv-server/src/routes.rs"],
                "error": false
            },
            "params": {
                "allowed_authors": ["alice", "bob"]
            }
        });

        assert!(
            eval_bool(
                "trigger.files.any(p => glob(p, 'crates/**')) && trigger.author in params.allowed_authors",
                &ctx
            )
            .unwrap()
        );
        assert!(
            !eval_bool("trigger.files.all(p => glob(p, 'docs/**'))", &ctx).unwrap()
        );
        assert!(eval_bool("len(trigger.files) > 0 && !trigger.error", &ctx).unwrap());
        assert!(eval_bool("trigger.number >= 100 && lower('ALICE') == trigger.author", &ctx).unwrap());
    }

    #[test]
    fn template_renderer_preserves_secret_placeholders_and_native_types() {
        let ctx = json!({
            "trigger": { "number": 42, "title": "Fix bug" },
            "agent_review": {
                "needs_changes": {
                    "summary": "Two issues found",
                    "comments": [{"path": "src/lib.rs", "line": 10}]
                }
            }
        });

        let text = render_template(
            "Review PR #{{trigger.number}} ({{trigger.title}}) auth={{secret.api_key}}",
            &ctx,
        );
        assert_eq!(text, "Review PR #42 (Fix bug) auth={{secret.api_key}}");

        let rendered_val = render_value_templates(
            &json!({
                "body": "{{agent_review.needs_changes.summary}}",
                "comments": "{{agent_review.needs_changes.comments}}",
                "header": "Bearer {{secret.local_api_token}}"
            }),
            &ctx,
        );
        assert_eq!(rendered_val["body"], json!("Two issues found"));
        assert_eq!(rendered_val["comments"], json!([{"path": "src/lib.rs", "line": 10}]));
        assert_eq!(rendered_val["header"], json!("Bearer {{secret.local_api_token}}"));
    }
}
