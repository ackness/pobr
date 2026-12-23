//! The `{range:x}` value-substitution engine: takes range-bearing modifier
//! text like `+(40-50) to maximum Life` and linearly resolves it to a
//! single-value string (via `range` in 0..1) for `mod_parser` to consume.
//!
//! Mirrors PoB2 `Modules/ItemTools.lua::applyRange` (77-326).
//!
//! **Current implementation is the naive linear tier** (no modScalability
//! table lookup) — this is the "no-table fallback" direction pinned down in
//! B3: `value = min + range*(max-min)`, including sign flipping and
//! increased/reduced-style antonym handling. This covers the vast majority
//! of single-value-slot modifiers (the `(min-max)` shape found in PoB
//! exported items and the ninja corpus).
//!
//! Not yet implemented (pending `mod_scalability.json` integration):
//! reverse lookup through modScalability combinations for multi-value-slot
//! modifiers, the 30+ `divide_by_*` / `per_minute_to_per_second`-style
//! format conversions, per-tag catalyst scalar scaling, and corruptedRange.
//! Once the table is wired in, this module can add format dispatch alongside
//! the linear fallback.
//!
//! Resolved text carries `approx` semantics (strictly speaking a
//! midpoint approximation rather than the exact in-game value when no table
//! is consulted), but **the modifier is never dropped** — that's the point
//! of this fix: range modifiers no longer disappear silently.

/// Linearly resolves every `(min-max)` range in `line` using `range` (0..1).
///
/// - The `+`/`-` prefix is preserved: `+` is kept when the result is
///   positive and the original had `+`; a negative-sign range
///   (`-(min-max)`) negates the whole result.
/// - `-N% increased` -> `N% reduced` and similar antonym rewrites (mirrors
///   ItemTools.lua:67-72 `antonymFunc`, applied after range resolution so
///   resolved negative values also flip cleanly).
/// - Text with no range is returned unchanged.
pub fn apply_range(line: &str, range: f64) -> String {
    let substituted = substitute_ranges(line, range);
    apply_antonyms(&substituted)
}

/// Rewrites `increased`<->`reduced` and `more`<->`less` antonyms: normalizes
/// `-N% increased X` to `N% reduced X` (mirrors ItemTools.lua's
/// `antonymFunc` + `:gsub("%-(%d+%.?%d*%%) (%a+)")`).
fn apply_antonyms(line: &str) -> String {
    // Matches `-<num>% <word>` where word is one of
    // increased/reduced/more/less -> flips the word and drops the sign.
    let mut out = String::with_capacity(line.len());
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'-'
            && let Some((consumed, replacement)) = try_antonym_at(&line[i..])
        {
            out.push_str(&replacement);
            i += consumed;
            continue;
        }
        // Push the current character (advance by UTF-8 char width).
        let ch_len = utf8_len(bytes[i]);
        out.push_str(&line[i..i + ch_len]);
        i += ch_len;
    }
    out
}

/// Tries to match `-<num>% <antonym-word>` at `s` (which starts with `-`);
/// on a hit returns (bytes consumed, replacement string).
fn try_antonym_at(s: &str) -> Option<(usize, String)> {
    debug_assert!(s.starts_with('-'));
    let rest = &s[1..];
    // Parse num (may include a decimal point).
    let num_end = rest
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(rest.len());
    if num_end == 0 {
        return None;
    }
    let num = &rest[..num_end];
    let after_num = &rest[num_end..];
    // Requires `% ` immediately after.
    let after_pct = after_num.strip_prefix("% ")?;
    // Take the word.
    let word_end = after_pct
        .find(|c: char| !c.is_ascii_alphabetic())
        .unwrap_or(after_pct.len());
    let word = &after_pct[..word_end];
    let antonym = match word {
        "increased" => "reduced",
        "reduced" => "increased",
        "more" => "less",
        "less" => "more",
        _ => return None,
    };
    // Consumes `-` + num + `% ` + word.
    let consumed = 1 + num_end + 2 + word_end;
    Some((consumed, format!("{num}% {antonym}")))
}

/// Replaces every `(min-max)` range with the concrete value
/// `min + range*(max-min)`, preserving `+`/`-` prefix semantics.
///
/// Mirrors the first gsub in ItemTools.lua:80-84:
/// `([%+-]?)%((%-?%d+%.?%d*)%-(%-?%d+%.?%d*)%)`.
fn substitute_ranges(line: &str, range: f64) -> String {
    let mut out = String::with_capacity(line.len());
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if let Some((consumed, value_text)) = try_range_at(&line[i..], range) {
            out.push_str(&value_text);
            i += consumed;
            continue;
        }
        let ch_len = utf8_len(bytes[i]);
        out.push_str(&line[i..i + ch_len]);
        i += ch_len;
    }
    out
}

/// Tries to match `[+-]?(min-max)` at `s`; on a hit returns (bytes consumed,
/// resolved value text).
fn try_range_at(s: &str, range: f64) -> Option<(usize, String)> {
    let mut idx = 0;
    let sign = match s.as_bytes().first() {
        Some(b'+') => {
            idx = 1;
            Some('+')
        }
        Some(b'-') => {
            idx = 1;
            Some('-')
        }
        _ => None,
    };
    let after_sign = &s[idx..];
    let inner = after_sign.strip_prefix('(')?;
    let close = inner.find(')')?;
    let body = &inner[..close];
    // body = "min-max" (min/max may include a sign or decimal). Split on the
    // separating hyphen (not min's own leading `-`).
    let (min_str, max_str) = split_range_body(body)?;
    let min = crate::parse_finite_f64(min_str)?;
    let max = crate::parse_finite_f64(max_str)?;
    let mut value = min + range * (max - min);
    if !value.is_finite() {
        return None;
    }
    if sign == Some('-') {
        value = -value;
    }
    // Integer-bounded ranges resolve to integer rolls in PoE2 (preventing
    // 6-digit export `{range:0.333333}` values from producing `7.999998` or
    // `20.999997999999998`, which fail integer modifier patterns). Ranges
    // with decimal bounds round symmetrically to at least 2 decimal places.
    let dp = decimal_places(min_str).max(decimal_places(max_str));
    value = if dp == 0 {
        value.round()
    } else {
        let factor = 10_f64.powi(dp.clamp(2, 6) as i32);
        (value * factor).round() / factor
    };
    let consumed = idx + 1 + close + 1; // sign + '(' + body + ')'
    // `+` prefix: only kept when the result is positive (mirrors vendor
    // `(sign == "+" and value > 0)`).
    let text = if sign == Some('+') && value > 0.0 {
        format!("+{}", fmt_value(value))
    } else {
        fmt_value(value)
    };
    Some((consumed, text))
}

fn decimal_places(s: &str) -> usize {
    s.split_once('.').map_or(0, |(_, frac)| frac.len())
}

/// Splits `min-max`: finds the first `-` after the leading character (min's
/// own leading negative sign doesn't count as the separator).
fn split_range_body(body: &str) -> Option<(&str, &str)> {
    let bytes = body.as_bytes();
    // Skip min's optional leading minus sign.
    let start = if bytes.first() == Some(&b'-') { 1 } else { 0 };
    let sep_rel = body[start..].find('-')?;
    let sep = start + sep_rel;
    Some((&body[..sep], &body[sep + 1..]))
}

/// Number -> text: integers drop the decimal point; otherwise keep it
/// (trimming trailing zeros), matching Lua's `tostring`.
fn fmt_value(v: f64) -> String {
    let v = if v == 0.0 { 0.0 } else { v };
    if (v - v.round()).abs() < 1e-12 && v.abs() < (i64::MAX as f64) {
        format!("{}", v.round() as i64)
    } else {
        let mut s = format!("{v}");
        if s.contains('.') {
            while s.ends_with('0') {
                s.pop();
            }
            if s.ends_with('.') {
                s.pop();
            }
        }
        s
    }
}

/// UTF-8 leading byte -> that character's byte length.
fn utf8_len(first: u8) -> usize {
    match first {
        0x00..=0x7F => 1,
        0xC0..=0xDF => 2,
        0xE0..=0xEF => 3,
        _ => 4,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ar(line: &str, range: f64) -> String {
        apply_range(line, range)
    }

    #[test]
    fn midpoint_single_range() {
        assert_eq!(ar("+(40-50) to maximum Life", 0.5), "+45 to maximum Life");
    }

    #[test]
    fn range_endpoints() {
        assert_eq!(ar("+(40-50) to maximum Life", 0.0), "+40 to maximum Life");
        assert_eq!(ar("+(40-50) to maximum Life", 1.0), "+50 to maximum Life");
    }

    #[test]
    fn integer_ranges_round_to_integers_and_decimal_ranges_keep_precision() {
        // 40 + 0.3*(50-40) = 43.
        assert_eq!(ar("+(40-50) to maximum Life", 0.3), "+43 to maximum Life");
        // Integer bounds round symmetrically (40 + 0.25*5 = 41.25 -> 41).
        assert_eq!(
            ar("(40-45)% increased Damage", 0.25),
            "41% increased Damage"
        );
        // Decimal bounds preserve at least 2 decimal places.
        assert_eq!(
            ar("(0.5-1.5)% increased Damage", 0.25),
            "0.75% increased Damage"
        );
        assert_eq!(
            ar("Gains (0.15-0.2) Charges per Second", 0.963),
            "Gains 0.2 Charges per Second"
        );
    }

    #[test]
    fn exported_six_digit_ranges_resolve_cleanly_to_integers() {
        // Real poe.ninja / PoB2 6-digit `{range:...}` values on integer bounds
        // previously formatted as `20.999997999999998`, `420.99994000000004`,
        // `7.999998`, causing integer modifier rules to drop the lines.
        assert_eq!(
            ar("Adds 1 to (10-30) Lightning Damage to Attacks", 0.5499999),
            "Adds 1 to 21 Lightning Damage to Attacks"
        );
        assert_eq!(
            ar("Also grants (350-500) Guard", 0.4733329333333336),
            "Also grants 421 Guard"
        );
        assert_eq!(
            ar("(6-10)% increased Rarity of Items found", 0.4999995),
            "8% increased Rarity of Items found"
        );
        assert_eq!(
            ar("(40-60)% increased Charges gained", 0.65000005),
            "53% increased Charges gained"
        );
    }

    #[test]
    fn two_ranges_in_one_line() {
        // adds (1-2) to (3-5) physical: each integer range rounds half away from zero.
        assert_eq!(
            ar("Adds (1-2) to (3-5) Physical Damage", 0.5),
            "Adds 2 to 4 Physical Damage"
        );
    }

    #[test]
    fn no_range_returns_unchanged() {
        assert_eq!(ar("+30 to maximum Life", 0.5), "+30 to maximum Life");
    }

    #[test]
    fn negative_range_prefix_negates() {
        // -(10-20)% negates the result: range 0.5 -> -(15) = -15.
        assert_eq!(
            ar("-(10-20)% to Fire Resistance", 0.5),
            "-15% to Fire Resistance"
        );
    }

    #[test]
    fn plus_sign_dropped_when_result_non_positive() {
        // +(0-0) -> value 0, not positive -> `+` is dropped (mirrors vendor
        // `value > 0`).
        assert_eq!(ar("+(0-0) to Strength", 0.5), "0 to Strength");
    }

    #[test]
    fn antonym_negative_increased_to_reduced() {
        assert_eq!(
            apply_antonyms("-20% increased Damage"),
            "20% reduced Damage"
        );
        assert_eq!(
            apply_antonyms("-15% more Fire Damage"),
            "15% less Fire Damage"
        );
    }

    #[test]
    fn negative_min_range() {
        // Integer bounds (-5-10) at 0.5 -> 2.5 -> rounds to 3.
        assert_eq!(ar("(-5-10)% increased Speed", 0.5), "3% increased Speed");
        // Decimal bounds (-5.0-10.0) at 0.5 -> keeps 2.5.
        assert_eq!(
            ar("(-5.0-10.0)% increased Speed", 0.5),
            "2.5% increased Speed"
        );
    }

    #[test]
    fn antonyms_apply_after_range_substitution() {
        assert_eq!(ar("-(10-20)% increased Damage", 0.5), "15% reduced Damage");
        assert_eq!(ar("(-10-10)% increased Damage", 0.0), "10% reduced Damage");
        assert_eq!(
            ar("-(10-20)% more Fire Damage", 0.5),
            "15% less Fire Damage"
        );
        assert_eq!(
            ar("(-10-10)% reduced Mana Cost", 0.0),
            "10% increased Mana Cost"
        );
    }

    #[test]
    fn fmt_value_rounds_near_integers_and_normalizes_negative_zero() {
        // 0.1 + 0.3 * (3.1 - 0.1) = 0.9999999999999999 in IEEE-754 f64.
        assert_eq!(ar("+(0.1-3.1) to Strength", 0.3), "+1 to Strength");
        // -(0-0) yields -0.0; normalized to "0".
        assert_eq!(ar("-(0-0) to Strength", 0.5), "0 to Strength");
        assert_eq!(fmt_value(-0.0), "0");
        assert_eq!(fmt_value(1.0 - 1e-13), "1");
        assert_eq!(fmt_value(-2.0 + 1e-13), "-2");
        // Huge values beyond i64::MAX must not saturate to i64::MAX.
        let huge = 1e25;
        assert_ne!(fmt_value(huge), format!("{}", i64::MAX));
    }

    #[test]
    fn non_finite_range_bounds_are_left_unchanged() {
        assert_eq!(ar("+(NaN-10) to Life", 0.5), "+(NaN-10) to Life");
        assert_eq!(ar("+(10-inf) to Life", 0.5), "+(10-inf) to Life");
        assert_eq!(ar("+(-inf-10) to Life", 0.5), "+(-inf-10) to Life");
        assert_eq!(ar("+(10-20) to Life", f64::NAN), "+(10-20) to Life");
    }
}
