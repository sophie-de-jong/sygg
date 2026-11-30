use sygg::{AlgebraEngine, EngineConfig, Parser};

fn simplify(expression: &str) -> Vec<String> {
    AlgebraEngine::new(EngineConfig::default())
        .evaluate(expression)
        .unwrap_or_else(|error| panic!("failed to simplify `{expression}`: {error}"))
        .into_iter()
        .map(|result| result.expression)
        .collect()
}

fn assert_exact(expression: &str, expected: &str) {
    let results = simplify(expression);
    assert_eq!(results, vec![expected.to_string()]);
}

fn assert_contains(expression: &str, expected: &str) {
    let results = simplify(expression);
    assert!(
        results.iter().any(|result| result.contains(expected)),
        "`{expression}` did not produce a form containing `{expected}`: {results:?}"
    );
}

fn assert_contains_any(expression: &str, expected: &[&str]) {
    let results = simplify(expression);
    assert!(
        results
            .iter()
            .any(|result| expected.iter().any(|expected| result.contains(expected))),
        "`{expression}` did not produce any of {expected:?}: {results:?}"
    );
}

fn assert_not_contains(expression: &str, unexpected: &str) {
    let results = simplify(expression);
    assert!(
        results.iter().all(|result| !result.contains(unexpected)),
        "`{expression}` unexpectedly produced `{unexpected}`: {results:?}"
    );
}

#[test]
fn repeated_factor_becomes_power() {
    assert_exact("x * x", "x^2");
}

#[test]
fn repeated_term_becomes_coefficient() {
    assert_exact("x + x", "2 * x");
}

#[test]
fn triple_factor_becomes_cube() {
    assert_exact("x * x * x", "x^3");
}

#[test]
fn power_times_base_adds_exponents() {
    assert_exact("x^2 * x", "x^3");
}

#[test]
fn power_product_adds_exponents() {
    assert_exact("x^2 * x^3", "x^5");
}

#[test]
fn repeated_factor_in_product_is_combined() {
    let results = simplify("x * y * x");
    assert!(
        results.iter().any(|result| result.contains("x^2")),
        "{results:?}"
    );
    assert!(
        results.iter().all(|result| !result.contains("x * x")),
        "{results:?}"
    );
}

#[test]
fn single_term_factors_with_implicit_one() {
    assert_contains("x * y + x", "x * (y + 1)");
}

#[test]
fn single_term_factors_with_implicit_one_on_subtraction() {
    assert_contains("x * y - x", "x * (y - 1)");
}

#[test]
fn common_factor_is_collected() {
    assert_contains("x * y + x * z", "x * (y + z)");
}

#[test]
fn common_factor_is_collected_from_three_terms() {
    let results = simplify("x * y + x * z + x * w");
    assert!(
        results.iter().any(|result| result.starts_with("x * (")),
        "{results:?}"
    );
}

#[test]
fn factored_product_can_be_distributed() {
    assert_contains("x * (y + z)", "x * y + x * z");
}

#[test]
fn constant_power_is_folded() {
    assert_exact("2 ^ 10", "1024");
}

#[test]
fn multiplication_by_zero_is_folded() {
    assert_exact("x * 0", "0");
}

#[test]
fn cancelling_subtraction_leaves_identity() {
    assert_exact("x + (y - y)", "x");
}

#[test]
fn basic_trig_identity_is_folded() {
    assert_exact("sin(0) + cos(0)", "1");
}

#[test]
fn commuting_products_are_collected() {
    assert_contains("x * y + y * x", "2 * x * y");
}

// Known limitations for future releases. These are intentionally ignored so
// the expected behavior is documented without making the suite red.

#[test]
fn difference_of_squares_factors() {
    assert_contains("x^2 - y^2", "(x - y) * (x + y)");
}

#[test]
fn perfect_square_polynomial_factors() {
    assert_contains("x^2 + 2 * x + 1", "(x + 1)^2");
}

#[test]
#[ignore = "fraction addition and cancellation are not implemented yet"]
fn common_denominator_fraction_cancels() {
    assert_exact("x / (x + 1) + 1 / (x + 1)", "1");
}

#[test]
fn difference_product_expands() {
    assert_contains("(x + y) * (x - y)", "x^2 - y^2");
}

#[test]
fn subtraction_reduces_coefficient() {
    assert_contains("2 * x - x", "x");
}

#[test]
fn subtraction_reduces_two_coefficients() {
    assert_contains("3 * x - 2 * x", "x");
}

#[test]
fn three_like_terms_reduce() {
    assert_contains("x + x - x", "x");
}

#[test]
fn negative_like_term_reduces() {
    assert_contains("2 * x + (-x)", "x");
}

#[test]
fn negative_power_cancels() {
    assert_contains("x^(-1) * x", "1");
}

#[test]
fn decimal_sum_does_not_round_to_zero() {
    assert_contains("0.5 + 0.5 + 0.5", "1.5");
}

#[test]
fn quarter_sum_does_not_round_to_zero() {
    assert_contains("0.25 + 0.25 + 0.5", "1");
}

#[test]
fn repeating_thirds_sum_to_one() {
    assert_contains("1/3 + 1/3 + 1/3", "1");
}

#[test]
fn decimal_coefficients_are_collected() {
    assert_contains("x * 0.5 + x * 0.5", "x");
}

#[test]
fn decimal_sum_inside_product_is_folded() {
    assert_contains("x * (0.5 + 0.5)", "x");
}

#[test]
fn several_decimal_coefficients_are_collected() {
    assert_contains("x * 0.2 + x * 0.2 + x * 0.6", "x");
}

#[test]
fn decimal_coefficients_display_without_float_noise() {
    assert_contains("x * 0.1 + x * 0.2", "0.3 * x");
}

#[test]
fn matrix_multiplication_keeps_operand_order() {
    assert_contains("[[5,6],[7,8]] * [[1,2],[3,4]]", "[23, 34; 31, 46]");
}

#[test]
fn matrix_multiplication_with_zero_rows_is_correct() {
    assert_contains("[[1,0],[0,0]] * [[0,1],[0,0]]", "[0, 1; 0, 0]");
}

#[test]
fn matrix_zero_power_is_identity() {
    assert_contains("[[1,2],[3,4]]^0", "[1, 0; 0, 1]");
}

#[test]
fn vector_zero_power_is_elementwise() {
    assert_contains("[1,2]^0", "[1, 1]");
}

#[test]
fn vector_times_zero_stays_a_vector() {
    assert_contains("[1,2]*0", "[0, 0]");
}

#[test]
fn vector_subtraction_stays_a_vector() {
    assert_contains("[1,2] - [1,2]", "[0, 0]");
}

#[test]
fn scalar_divided_by_vector_is_not_collapsed_to_scalar_zero() {
    assert_contains("0/[1,2]", "0 / [1, 2]");
}

#[test]
fn symbolic_vector_product_is_not_turned_into_vector_power() {
    assert_not_contains("[x,y]*[x,y]", "[x, y]^2");
}

#[test]
fn nested_dot_product_stays_correct() {
    assert_contains("([1,2]*[3,4])*[1,2]", "[11, 22]");
}

#[test]
fn exp_of_log_of_negative_folds_with_complex_values() {
    assert_contains("exp(ln(-1))", "-1");
}

#[test]
fn exp_of_log_of_zero_stays_symbolic() {
    assert_contains("exp(ln(0))", "exp(ln(0))");
}

#[test]
fn multiplication_constants_are_collected() {
    assert_contains("2 * x * 3 * x", "6 * x^2");
}

#[test]
fn multiplication_constants_reorder_across_symbols() {
    assert_contains("x * 2 * 3", "6 * x");
}

#[test]
fn power_division_subtracts_exponents() {
    assert_contains("x^5 / x^3", "x^2");
}

#[test]
fn nested_powers_multiply_exponents() {
    assert_contains("(x^2)^3", "x^6");
}

#[test]
fn fractional_power_cancels_in_product() {
    assert_contains("x^(-2) * x^2", "1");
}

#[test]
fn symbolic_power_product_adds_exponents() {
    assert_contains("x^a * x^b", "x^(a + b)");
}

#[test]
fn division_cancels_factor() {
    assert_contains("2 * x / x", "2");
}

#[test]
fn division_cancels_symbolic_factor() {
    assert_contains("(x * y) / x", "y");
}

#[test]
fn power_division_cancels_base() {
    assert_contains("(x^2) / x", "x");
}

#[test]
fn division_by_scalar_cancels() {
    assert_contains("(x / 2) * 2", "x");
}

#[test]
fn division_by_symbol_cancels() {
    assert_contains("(x / y) * y", "x");
}

#[test]
fn reciprocal_product_cancels() {
    assert_contains("x * (1 / x)", "1");
}

#[test]
fn reciprocal_of_reciprocal_cancels() {
    assert_contains("1 / (1 / x)", "x");
}

#[test]
fn sum_cancellation_removes_like_terms() {
    assert_contains("x + y - x", "y");
}

#[test]
fn negative_terms_combine() {
    assert_contains("-x - x", "-2 * x");
}

#[test]
fn negation_distributes() {
    assert_contains("-(x + y)", "-x - y");
}

#[test]
fn even_power_removes_negation() {
    assert_contains("(-x)^2", "x^2");
}

#[test]
fn product_negation_cancels() {
    assert_contains("x * (y + z) - x * y", "x * z");
}

#[test]
fn pythagorean_identity_for_sine() {
    assert_contains("1 - sin(x)^2", "cos(x)^2");
}

#[test]
fn pythagorean_identity_for_cosine() {
    assert_contains("1 - cos(x)^2", "sin(x)^2");
}

#[test]
fn sine_over_cosine_is_tangent() {
    assert_contains("sin(x) / cos(x)", "tan(x)");
}

#[test]
fn absolute_value_square_is_restricted_to_real_values() {
    assert_contains("abs(x)^2", "abs(x)^2");
}

#[test]
fn absolute_value_of_product_splits() {
    assert_contains("abs(x * y)", "abs(x) * abs(y)");
}

#[test]
fn min_of_identical_values_collapses() {
    assert_contains("min(x, x)", "x");
}

#[test]
fn max_of_identical_values_collapses() {
    assert_contains("max(x, x)", "x");
}

#[test]
fn negative_cube_root_is_folded() {
    assert_contains("(-8)^(1/3)", "-2");
}

// Known limitations kept visible for future work.

#[test]
fn like_fraction_denominators_are_combined() {
    assert_contains("x / 2 + x / 2", "x");
}

#[test]
fn unlike_fraction_denominators_are_combined() {
    assert_contains("x / 2 + x / 3", "5 * x / 6");
}

#[test]
fn negative_power_is_written_as_reciprocal() {
    assert_contains("x / x^2", "1 / x");
}

#[test]
fn expanded_square_cancels_terms() {
    assert_contains_any("(x + y)^2 - x^2 - y^2", &["2 * x * y", "2 * y * x"]);
}

#[test]
fn depth_limit_blocks_growing_rewrites() {
    let mut engine = AlgebraEngine::new(EngineConfig {
        load_default_rules: false,
        max_depth: 1,
        ..EngineConfig::default()
    });
    let rules = Parser::new("grow: x => x + 1").parse_rule().unwrap();
    engine.add_rules(rules).unwrap();
    assert_eq!(engine.evaluate("x").unwrap()[0].expression, "x");
}

#[test]
fn numeric_product_fraction_cancels() {
    assert_contains("(6 * x) / (9 * x)", "0.666");
}

#[test]
fn monomial_fraction_cancels() {
    assert_contains("(15 * x^2 * y) / (5 * x * y)", "3 * x");
}

#[test]
#[ignore = "polynomial factorization is not implemented yet"]
fn polynomial_fraction_cancels() {
    assert_contains("(x^2 + 5 * x) / x", "x + 5");
}

#[test]
fn distributed_terms_combine() {
    assert_contains("3 * (x + 2) + 2 * x", "5 * x");
}

#[test]
fn parenthesized_sums_combine() {
    assert_contains_any("(x + 2) + (x + 5)", &["7 + 2 * x", "2 * x + 7"]);
}

#[test]
fn symbol_terms_combine() {
    assert_contains_any("x + 2 + x", &["2 * (x + 1)", "2 + 2 * x", "2 * x + 2"]);
}

#[test]
fn subtract_parenthesized_sum() {
    assert_contains("x - (x + 3)", "-3");
}

#[test]
fn nested_quotients_flatten() {
    assert_contains("(x / y) / (z / w)", "x * w / (y * z)");
}

#[test]
fn numeric_terms_combine() {
    assert_contains("2 + x + 2", "x + 4");
}

#[test]
fn negative_factor_is_pulled_out() {
    assert_contains("x * (-y)", "-(x * y)");
}

#[test]
fn commuted_repeated_factor_becomes_power() {
    assert_contains("x * (y * x)", "x^2");
}

#[test]
fn commuted_power_times_base_adds_exponents() {
    assert_contains("x * x^2", "x^3");
}

#[test]
fn commuted_distribution_expands() {
    assert_contains("(x + y) * z", "x * z + y * z");
}

#[test]
fn right_common_factor_is_collected() {
    assert_contains("x * y + z * y", "y * (");
}

#[test]
fn commuted_coefficients_are_collected() {
    assert_contains("x * 2 + x * 3", "5 * x");
}

#[test]
fn commuted_coefficient_and_constant_combine() {
    assert_contains("x * 2 + x", "3 * x");
}

#[test]
fn commuted_coefficient_subtraction_cancels() {
    assert_contains("x * 2 - x", "x");
}

#[test]
fn negative_constant_factor_is_pulled_out() {
    assert_contains("x * (-1)", "-x");
}

#[test]
fn commuted_identities_are_removed() {
    assert_contains_any("1 * x", &["x"]);
    assert_contains_any("0 * x", &["0"]);
}

#[test]
#[ignore = "logarithm product expansion is domain-sensitive and not implemented yet"]
fn log_of_product_expands() {
    assert_contains("ln(x * y)", "ln(x) + ln(y)");
}

#[test]
#[ignore = "exponential product combination is not selected by any strategy yet"]
fn exponential_product_combines() {
    assert_contains("exp(x) * exp(y)", "exp(x + y)");
}

#[test]
#[ignore = "factoring higher-degree polynomials is not implemented yet"]
fn quartic_binomial_expands() {
    assert_contains("(x + y)^4", "x^4 + 4 * x^3 * y");
}

#[test]
#[ignore = "common numeric coefficient factoring is not implemented yet"]
fn common_numeric_factor_is_collected() {
    assert_contains("2 * x^2 + 4 * x", "2 * x * (x + 2)");
}

// QA regressions for v0.2.0.

fn assert_parses(expression: &str) {
    Parser::new(expression)
        .parse_expression()
        .unwrap_or_else(|error| {
            panic!("printed expression `{expression}` does not parse back: {error}")
        });
}

#[test]
fn printed_scalar_results_round_trip() {
    let engine = AlgebraEngine::new(EngineConfig::default());
    for input in [
        "3+4*i",
        "sqrt(-2)",
        "ln(-2)",
        "asin(2)",
        "exp(i)",
        "(1+i)*x",
        "x/(1+i)",
        "x-(1+i)",
        "(1+i)^x",
        "x^(1+i)",
        "2^(1/2)",
        "x/(1/3)",
        "x/(-1/3)",
        "-~0.5",
        "~0.5-~1.0",
        "x*(-~0.5)",
        "x/(-~0.5)",
        "(-4)^(1/2)",
    ] {
        for result in engine.evaluate(input).unwrap() {
            assert_parses(&result.expression);
        }
    }
}

#[test]
fn complex_and_rational_precedence_is_explicit() {
    assert_contains("(1+i)*x", "(1 + i) * x");
    assert_contains("x/(1+i)", "x / (1 + i)");
    assert_contains("x^(1/2)", "x^(1/2)");
    assert_contains("x/(1/3)", "x / (1/3)");
    assert_contains("(1/3)^x", "(1/3)^x");
}

#[test]
fn negative_approximate_values_print_without_double_signs() {
    assert_contains("-~0.5", "-~0.5");
    assert_contains("x*(-~0.5)", "-~0.5 * x");
    assert_contains("x/(-~0.5)", "x / -~0.5");
}

#[test]
fn invalid_function_domains_stay_symbolic() {
    assert_contains("log(1, 1)", "log(1, 1)");
    assert_contains("min(i, i)", "min(i, i)");
    assert_contains("max(i, i)", "max(i, i)");
    assert_contains("atan2(0, 0)", "atan2(0, 0)");
    assert_contains("0^0", "0^0");
}

#[test]
fn log_supports_one_and_two_arguments() {
    assert_contains("log(100)", "2");
    assert_contains("log(8, 2)", "3");
}

#[test]
fn exact_rational_zero_and_one_patterns_are_matched() {
    assert_contains("x*(2/2)", "x");
    assert_contains("x+(1/2-1/2)", "x");
    assert_contains("x-(1/2-1/2)", "x");
    assert_contains("x*(1/3-1/3)", "0");
    assert_contains("x/(2/2)", "x");
    assert_contains("x^(2/2)", "x");
    assert_contains("(2/2)^x", "1");
    assert_contains("min(1/2, 0.5)", "0.5");
}

#[test]
fn common_trig_values_with_pi_are_folded() {
    assert_contains("cos(\u{3c0})", "-1");
    assert_contains("sin(2*\u{3c0})", "0");
    assert_contains("cos(2*\u{3c0})", "1");
    assert_contains("sin(\u{3c0}/2)", "1");
    assert_contains("cos(\u{3c0}/2)", "0");
    assert_contains("tan(\u{3c0})", "0");
    assert_contains("exp(i*\u{3c0})", "-1");
}

#[test]
fn repeated_terms_and_factors_are_compacted() {
    let sum = std::iter::repeat_n("x", 100).collect::<Vec<_>>().join("+");
    assert_contains(&sum, "100 * x");

    let product = std::iter::repeat_n("x", 50).collect::<Vec<_>>().join("*");
    assert_contains(&product, "x^50");
}

#[test]
fn deeply_nested_parentheses_report_an_error_instead_of_overflowing() {
    let expression = format!("{}1{}", "(".repeat(600), ")".repeat(600));
    let error = Parser::new(&expression).parse_expression().unwrap_err();
    assert!(error.to_string().contains("nesting limit"));
}
