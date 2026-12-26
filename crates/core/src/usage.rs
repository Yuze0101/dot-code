//! Token accounting shared by providers, metrics and pricing.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cached_tokens: u64,
}

impl Usage {
    pub fn add_assign(&mut self, other: Usage) {
        self.input_tokens += other.input_tokens;
        self.output_tokens += other.output_tokens;
        self.cached_tokens += other.cached_tokens;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_assign_sums_all_three_counters() {
        let mut total = Usage::default();
        total.add_assign(Usage {
            input_tokens: 10,
            output_tokens: 4,
            cached_tokens: 2,
        });
        total.add_assign(Usage {
            input_tokens: 5,
            output_tokens: 1,
            cached_tokens: 3,
        });
        assert_eq!(
            total,
            Usage {
                input_tokens: 15,
                output_tokens: 5,
                cached_tokens: 5,
            }
        );
    }
}
