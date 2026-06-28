// `[prefill]` pre-schedulable-decision region annotation + S-discovery.
// Uses the bundled single-byte tokenizer (token id == byte value), so it needs
// no model download (no openssl) — runs anywhere the parser crate builds.

use llguidance::{
    api::TopLevelGrammar, toktrie::ApproximateTokEnv, Matcher, ParserFactory, TokenParser,
};

fn make_parser(lark: &str) -> TokenParser {
    let env = ApproximateTokEnv::single_byte_env();
    let factory = ParserFactory::new_simple(&env).unwrap();
    let grm = TopLevelGrammar::from_lark(lark.to_string());
    let mut parser = factory.create_parser(grm).unwrap();
    parser.start_without_prompt();
    parser
}

fn consume(p: &mut TokenParser, byte: u8) {
    let n = p.consume_token(byte as u32).unwrap();
    assert_eq!(n, 0, "unexpected backtrack consuming {:?}", byte as char);
}

#[test]
fn test_prefill_region_transitions() {
    // "x" scaffolding, then `dec` is the [prefill] decision, then forced "yz".
    let lark = r#"
        start: "x" dec "yz"
        dec[prefill]: "p" | "q"
    "#;
    let mut p = make_parser(lark);

    // Before "x": parsing `start`'s body, not a [prefill] rule.
    assert!(!p.is_prefill_region(), "start of grammar");
    consume(&mut p, b'x');

    // The `dec` decision: inside the [prefill] region (two legal continuations).
    assert!(p.is_prefill_region(), "at the dec decision");
    consume(&mut p, b'p');

    // After `dec` completes: back in `start`, out of the region.
    assert!(!p.is_prefill_region(), "after dec, before yz");
}

#[test]
fn test_no_prefill_by_default() {
    // A plain grammar never reports a [prefill] region.
    let lark = r#"
        start: dec
        dec: "p" | "q"
    "#;
    let p = make_parser(lark);
    assert!(!p.is_prefill_region());
}

#[test]
fn test_prefill_region_survives_inlining() {
    // Proves the rule survives inlining (is_special): with `start: dec` a
    // non-special `dec` would be inlined into `start` and the flag lost.
    let lark = r#"
        start: dec
        dec[prefill]: "p" | "q"
    "#;
    let p = make_parser(lark);
    assert!(p.is_prefill_region());
}

#[test]
fn test_compute_prefill_ff_tokens_predicts_span() {
    // After the [prefill] decision, "yz" is forced regardless of p/q
    // (decision-independent). compute_prefill_ff_tokens must surface that span
    // BEFORE the decision is consumed, and must NOT mutate the live matcher.
    let lark = r#"
        start: "x" dec "yz"
        dec[prefill]: "p" | "q"
    "#;
    let mut m = Matcher::new(Ok(make_parser(lark)));
    m.consume_tokens(&[b'x' as u32]).unwrap();

    // At the decision.
    assert!(m.is_prefill_region(), "at the dec decision");

    // Predict the decision-independent forced span S.
    let s_pred = m.compute_prefill_ff_tokens();
    assert!(!s_pred.is_empty(), "decision-independent forced span must be non-empty");

    // compute_prefill_ff_tokens must be side-effect free: the live matcher is still
    // at the (un-advanced) decision, so the real ff here is empty.
    assert!(m.is_prefill_region(), "live matcher unmoved after predict");
    assert!(
        m.compute_ff_tokens().is_empty(),
        "still pre-decision: nothing forced on the live matcher yet"
    );

    // Now commit a real decision: the actual forced span must equal the prediction.
    m.consume_tokens(&[b'p' as u32]).unwrap();
    assert_eq!(m.compute_ff_tokens(), s_pred, "S_pred must equal S_actual");
}

#[test]
fn test_prefill_span_is_decision_independent() {
    // The two decision branches (p, q) must lead to the same forced span — this is
    // the property the [prefill] annotation asserts and the guaranteed path relies
    // on. (compute_prefill_ff_tokens picks one branch; here we check both agree.)
    let lark = r#"
        start: "x" dec "yz"
        dec[prefill]: "p" | "q"
    "#;

    let mut mp = Matcher::new(Ok(make_parser(lark)));
    mp.consume_tokens(&[b'x' as u32, b'p' as u32]).unwrap();
    let span_p = mp.compute_ff_tokens();

    let mut mq = Matcher::new(Ok(make_parser(lark)));
    mq.consume_tokens(&[b'x' as u32, b'q' as u32]).unwrap();
    let span_q = mq.compute_ff_tokens();

    assert_eq!(span_p, span_q, "forced span must not depend on the decision");
    assert!(!span_p.is_empty());
}
