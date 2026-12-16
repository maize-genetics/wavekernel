//! WK25 predicts IDs only on the short path. A tie reruns the whole
//! group, since a short nonwinner may be the unique full winner.
use super::{Method, Result};

#[derive(Debug, PartialEq)]
pub struct Decision {
    pub ids: Vec<u32>,
    pub full_cost: Option<u32>,
}

pub fn predict(
    method: Method,
    has_short: bool,
    mut score: impl FnMut(bool) -> Result<(u32, Vec<u32>)>,
) -> Result<Option<Decision>> {
    if matches!(method, Method::Short | Method::Refine) {
        if has_short {
            let (_, ids) = score(true)?;
            if method == Method::Short || ids.len() == 1 {
                return Ok(Some(Decision {
                    ids,
                    full_cost: None,
                }));
            }
        } else if method == Method::Short {
            return Ok(None);
        }
    }
    let (cost, ids) = score(false)?;
    Ok(Some(Decision {
        ids,
        full_cost: Some(cost),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use Method::*;

    #[test]
    fn non_equivalence_and_ordered_ties() {
        for (short, long) in [
            (vec![7], vec![7, 2]),
            (vec![7, 2], vec![2]),
            (vec![7], vec![2]),
            (vec![7, 2], vec![9]),
            (vec![7, 2], vec![7, 2]),
            (vec![2, 7], vec![2, 7]),
            (vec![7], vec![7]),
        ] {
            for method in [Short, Refine, Full] {
                let mut calls = vec![];
                let decision = predict(method, true, |is_short| {
                    calls.push(is_short);
                    Ok(if is_short {
                        (0, short.clone())
                    } else {
                        (8, long.clone())
                    })
                })
                .unwrap()
                .unwrap();
                let full = method == Full || (method == Refine && short.len() > 1);
                assert_eq!(decision.full_cost, full.then_some(8));
                assert_eq!(decision.ids, if full { &long } else { &short }.as_slice());
                assert_eq!(
                    calls,
                    match (method, full) {
                        (Full, _) => vec![false],
                        (_, true) => vec![true, false],
                        _ => vec![true],
                    }
                );
            }
        }
    }

    #[test]
    fn missing_nested_window() {
        assert_eq!(predict(Short, false, |_| unreachable!()).unwrap(), None);
        let result = predict(Refine, false, |is_short| {
            assert!(!is_short);
            Ok((10, vec![8, 1]))
        })
        .unwrap()
        .unwrap();
        assert_eq!(result.full_cost, Some(10));
        assert_eq!(result.ids, [8, 1]);
    }
}
