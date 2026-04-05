use std::collections::HashMap;

use crate::bitboard::{BoardInteger, BOARD_HEIGHT, BOARD_WIDTH};
use crate::book::Book;
use crate::position::Position;
use crate::score::Score;
use crate::solver::Solver;

const INF: u64 = u64::MAX / 4;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Query {
    Win,
    NonLoss,
}

impl Query {
    fn next(self) -> Self {
        match self {
            Query::Win => Query::NonLoss,
            Query::NonLoss => Query::Win,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct QueryKey {
    position_code: BoardInteger,
    query: Query,
}

#[derive(Clone, Debug)]
struct Node {
    position: Position,
    query: Query,
    want: bool,
    proof: u64,
    disproof: u64,
    expanded: bool,
    children: Vec<usize>,
}

impl Node {
    fn is_or_node(&self) -> bool {
        self.want
    }
}

pub struct PnsSolver {
    position: Position,
    work_count: usize,
    book: Option<Box<Book>>,
    exact_cache: HashMap<QueryKey, bool>,
    nodes: Vec<Node>,
}

impl PnsSolver {
    pub fn new() -> Self {
        Self {
            position: Position::empty(),
            work_count: 0,
            book: None,
            exact_cache: HashMap::new(),
            nodes: Vec::new(),
        }
    }

    fn solve_query(&mut self, position: Position, query: Query) -> bool {
        let position = position.normalize();
        let query_key = QueryKey {
            position_code: position.to_normalized_position_code().0,
            query,
        };
        if let Some(value) = self.lookup_query_value(position, query) {
            return value;
        }

        self.nodes.clear();
        let root_id = self.push_node(position, query, true);
        while self.nodes[root_id].proof != 0 && self.nodes[root_id].disproof != 0 {
            let path = self.select_most_proving_path(root_id);
            let leaf_id = *path.last().expect("Most proving path should not be empty");
            self.expand(leaf_id);
            for &node_id in path.iter().rev() {
                self.update_numbers(node_id);
                self.record_exact_value(node_id);
            }
        }

        let result = self.nodes[root_id].proof == 0;
        self.exact_cache.insert(query_key, result);
        result
    }

    fn push_node(&mut self, position: Position, query: Query, want: bool) -> usize {
        let (proof, disproof) = match self.lookup_query_value(position, query) {
            Some(value) if value == want => (0, INF),
            Some(_) => (INF, 0),
            None => (1, 1),
        };

        let node_id = self.nodes.len();
        self.nodes.push(Node {
            position,
            query,
            want,
            proof,
            disproof,
            expanded: false,
            children: Vec::new(),
        });
        node_id
    }

    fn lookup_query_value(&mut self, position: Position, query: Query) -> Option<bool> {
        let position = position.normalize();
        let query_key = QueryKey {
            position_code: position.to_normalized_position_code().0,
            query,
        };
        if let Some(value) = self.exact_cache.get(&query_key) {
            return Some(*value);
        }

        let exact_score = self.get_exact_score(position);
        if exact_score.is_exact() {
            let value = query_matches_score(query, exact_score);
            self.exact_cache.insert(query_key, value);
            return Some(value);
        }

        None
    }

    fn get_exact_score(&self, position: Position) -> Score {
        if position.current.has_won() {
            return Score::Win;
        }
        if position.other.has_won() {
            return Score::Loss;
        }
        if position.get_ply() == BOARD_WIDTH * BOARD_HEIGHT {
            return Score::Draw;
        }

        for column in 0..BOARD_WIDTH {
            let dropped = position.drop(column);
            if dropped.is_legal() && dropped.has_won() {
                return Score::Win;
            }
        }

        let immediate_enemy_threats = position.to_other_perspective().get_immediate_wins();
        if immediate_enemy_threats.count_moves() > 1 {
            return Score::Loss;
        }

        if let Some(book) = &self.book {
            if book.contains_ply(position.get_ply()) {
                let score = book.get(&position);
                if score.is_exact() {
                    return score;
                }
            }
        }

        Score::Unknown
    }

    fn select_most_proving_path(&self, root_id: usize) -> Vec<usize> {
        let mut path = vec![root_id];
        let mut node_id = root_id;
        loop {
            let node = &self.nodes[node_id];
            if !node.expanded || node.children.is_empty() {
                return path;
            }

            let next_child = if node.is_or_node() {
                *node
                    .children
                    .iter()
                    .min_by_key(|&&child_id| {
                        let child = &self.nodes[child_id];
                        (child.proof, child.disproof)
                    })
                    .expect("Expanded node should have children")
            } else {
                *node
                    .children
                    .iter()
                    .min_by_key(|&&child_id| {
                        let child = &self.nodes[child_id];
                        (child.disproof, child.proof)
                    })
                    .expect("Expanded node should have children")
            };

            path.push(next_child);
            node_id = next_child;
        }
    }

    fn expand(&mut self, node_id: usize) {
        if self.nodes[node_id].proof == 0 || self.nodes[node_id].disproof == 0 {
            return;
        }
        if self.nodes[node_id].expanded {
            return;
        }

        self.work_count += 1;

        let position = self.nodes[node_id].position;
        let query = self.nodes[node_id].query;
        let want = self.nodes[node_id].want;

        let mut legal_moves = position.get_legal_moves();
        let (_normalized, symmetric) = position.to_normalized_position_code();
        if symmetric {
            legal_moves = legal_moves.get_left_half();
        }

        let mut children = Vec::new();
        for column in 0..BOARD_WIDTH {
            if legal_moves.has_move(column) {
                let child_position = position
                    .position_after_drop(column)
                    .expect("Legal move should produce a child position")
                    .normalize();
                let child_id = self.push_node(child_position, query.next(), !want);
                children.push(child_id);
            }
        }

        self.nodes[node_id].expanded = true;
        self.nodes[node_id].children = children;
        self.update_numbers(node_id);
    }

    fn update_numbers(&mut self, node_id: usize) {
        if !self.nodes[node_id].expanded {
            return;
        }

        let is_or_node = self.nodes[node_id].is_or_node();
        let children = self.nodes[node_id].children.clone();
        if children.is_empty() {
            return;
        }

        let (proof, disproof) = if is_or_node {
            let proof = children
                .iter()
                .map(|&child_id| self.nodes[child_id].proof)
                .min()
                .unwrap_or(INF);
            let disproof = capped_sum(
                children
                    .iter()
                    .map(|&child_id| self.nodes[child_id].disproof),
            );
            (proof, disproof)
        } else {
            let proof = capped_sum(children.iter().map(|&child_id| self.nodes[child_id].proof));
            let disproof = children
                .iter()
                .map(|&child_id| self.nodes[child_id].disproof)
                .min()
                .unwrap_or(INF);
            (proof, disproof)
        };

        self.nodes[node_id].proof = proof;
        self.nodes[node_id].disproof = disproof;
    }

    fn record_exact_value(&mut self, node_id: usize) {
        let node = &self.nodes[node_id];
        let value = if node.proof == 0 {
            Some(node.want)
        } else if node.disproof == 0 {
            Some(!node.want)
        } else {
            None
        };

        if let Some(value) = value {
            let key = QueryKey {
                position_code: node.position.to_normalized_position_code().0,
                query: node.query,
            };
            if let Some(existing) = self.exact_cache.insert(key, value) {
                debug_assert_eq!(existing, value);
            }
        }
    }
}

impl Default for PnsSolver {
    fn default() -> Self {
        Self::new()
    }
}

impl Solver for PnsSolver {
    fn reset(&mut self) {
        self.work_count = 0;
        self.exact_cache.clear();
        self.nodes.clear();
    }

    fn reset_work_count(&mut self) {
        self.work_count = 0;
    }

    fn set_position(&mut self, position: Position) {
        self.position = position;
    }

    fn solve(&mut self) -> Score {
        let position = self.position.normalize();
        let exact_score = self.get_exact_score(position);
        if exact_score.is_exact() {
            return exact_score;
        }

        if self.solve_query(position, Query::Win) {
            return Score::Win;
        }
        if self.solve_query(position, Query::NonLoss) {
            return Score::Draw;
        }
        Score::Loss
    }

    fn work_count(&self) -> usize {
        self.work_count
    }

    fn work_unit_name(&self) -> &'static str {
        "expanded PNS nodes"
    }

    fn set_book(&mut self, book: Option<Box<Book>>) {
        self.book = book;
    }
}

fn query_matches_score(query: Query, score: Score) -> bool {
    match query {
        Query::Win => score == Score::Win,
        Query::NonLoss => score != Score::Loss,
    }
}

fn capped_sum(values: impl Iterator<Item = u64>) -> u64 {
    let mut total: u64 = 0;
    for value in values {
        total = total.saturating_add(value);
        if total >= INF {
            return INF;
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Engine;

    enum PositionSpec<'a> {
        Variation(&'a str),
        Hex(&'a str),
    }

    impl PositionSpec<'_> {
        fn parse(&self) -> Position {
            match self {
                PositionSpec::Variation(variation) => Position::from_variation(variation).unwrap(),
                PositionSpec::Hex(hex) => Position::from_hex_string(hex).unwrap(),
            }
        }

        fn label(&self) -> &str {
            match self {
                PositionSpec::Variation(variation) => variation,
                PositionSpec::Hex(hex) => hex,
            }
        }
    }

    fn solve_with_engine(position_spec: &PositionSpec<'_>, use_book: bool) -> Score {
        let position = position_spec.parse();
        let mut engine = Engine::new();
        if use_book {
            engine.set_book(Box::new(Book::standard()));
        }
        engine.set_position(position);
        engine.solve()
    }

    fn solve_with_pns(position_spec: &PositionSpec<'_>, use_book: bool) -> Score {
        let position = position_spec.parse();
        let mut solver = PnsSolver::new();
        if use_book {
            solver.set_book(Some(Box::new(Book::standard())));
        }
        solver.set_position(position);
        solver.solve()
    }

    #[test]
    fn pns_matches_negamax_on_curated_witnesses() {
        let positions = [
            (PositionSpec::Variation("112233"), false),
            (PositionSpec::Variation("112233554"), false),
            (PositionSpec::Hex("0000040821604081"), true),
        ];
        let mut saw_win = false;
        let mut saw_draw = false;
        let mut saw_loss = false;

        for (position, use_book) in positions {
            let expected = solve_with_engine(&position, use_book);
            let actual = solve_with_pns(&position, use_book);
            assert_eq!(
                actual,
                expected,
                "Mismatch for position {}",
                position.label()
            );
            saw_win |= expected == Score::Win;
            saw_draw |= expected == Score::Draw;
            saw_loss |= expected == Score::Loss;
        }

        assert!(saw_win, "Witness set should include a winning position");
        assert!(saw_draw, "Witness set should include a drawing position");
        assert!(saw_loss, "Witness set should include a losing position");
    }

    #[test]
    #[ignore = "Hard benchmark witnesses are for manual parity checks, not the default fast test run"]
    fn pns_matches_negamax_on_hard_benchmark_witnesses() {
        for position in [
            PositionSpec::Variation("dce"),
            PositionSpec::Variation("acegdGA"),
        ] {
            let expected = solve_with_engine(&position, false);
            let actual = solve_with_pns(&position, false);
            assert_eq!(
                actual,
                expected,
                "Mismatch for position {}",
                position.label()
            );
        }
    }
}
