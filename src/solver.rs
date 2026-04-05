use crate::book::Book;
use crate::position::Position;
use crate::score::Score;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Algorithm {
    Negamax,
    Pns,
}

impl Algorithm {
    pub fn as_str(self) -> &'static str {
        match self {
            Algorithm::Negamax => "negamax",
            Algorithm::Pns => "pns",
        }
    }

    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "negamax" => Ok(Algorithm::Negamax),
            "pns" => Ok(Algorithm::Pns),
            _ => Err(format!("Unsupported algorithm: {}", value)),
        }
    }
}

pub trait Solver {
    fn reset(&mut self);
    fn reset_work_count(&mut self);
    fn set_position(&mut self, position: Position);
    fn solve(&mut self) -> Score;
    fn work_count(&self) -> usize;
    fn work_unit_name(&self) -> &'static str;
    fn set_book(&mut self, book: Option<Box<Book>>);
}
