use crate::core::usage::Usage;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Price {
    pub input_per_million: f64,
    pub output_per_million: f64,
    pub cached_input_per_million: f64,
}

pub fn price_for(model: &str) -> Option<Price> {
    let model = model.to_ascii_lowercase();
    let table: [(&str, Price); 6] = [
        (
            "gpt-4o",
            Price {
                input_per_million: 2.5,
                output_per_million: 10.0,
                cached_input_per_million: 1.25,
            },
        ),
        (
            "gpt-4.1",
            Price {
                input_per_million: 2.0,
                output_per_million: 8.0,
                cached_input_per_million: 0.5,
            },
        ),
        (
            "gpt-5",
            Price {
                input_per_million: 1.25,
                output_per_million: 10.0,
                cached_input_per_million: 0.125,
            },
        ),
        (
            "claude-sonnet-4",
            Price {
                input_per_million: 3.0,
                output_per_million: 15.0,
                cached_input_per_million: 0.3,
            },
        ),
        (
            "claude-opus-4",
            Price {
                input_per_million: 15.0,
                output_per_million: 75.0,
                cached_input_per_million: 1.5,
            },
        ),
        (
            "claude-haiku-4",
            Price {
                input_per_million: 1.0,
                output_per_million: 5.0,
                cached_input_per_million: 0.1,
            },
        ),
    ];
    table
        .iter()
        .find(|(prefix, _)| model.starts_with(prefix))
        .map(|(_, price)| *price)
}

pub fn estimate_cost(price: Price, usage: Usage) -> f64 {
    let cached = usage.cached_tokens.min(usage.input_tokens);
    let uncached = usage.input_tokens - cached;
    (uncached as f64 * price.input_per_million
        + cached as f64 * price.cached_input_per_million
        + usage.output_tokens as f64 * price.output_per_million)
        / 1_000_000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cost_uses_cached_input_rate() {
        let price = Price {
            input_per_million: 2.0,
            output_per_million: 10.0,
            cached_input_per_million: 0.5,
        };
        let usage = Usage {
            input_tokens: 1_000_000,
            output_tokens: 100_000,
            cached_tokens: 200_000,
        };
        let cost = estimate_cost(price, usage);
        assert!((cost - 2.7).abs() < 1e-9, "{cost}");
    }

    #[test]
    fn known_model_has_a_price() {
        assert!(price_for("gpt-4o-mini").is_some());
        assert!(price_for("unknown-model").is_none());
    }
}
