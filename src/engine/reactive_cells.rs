//! Reactive Notebook Calculation Cells & Jupyter `.ipynb` (nbformat v4) Import/Export.
//!
//! Cells evaluate sequentially in dependency order (`g = 9.81`, `t = 4`, `v = g * t`, `h = 0.5 * g * t^2`),
//! updating all downstream results live whenever any upstream parameter changes.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::engine::cas::parse_expr;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReactiveCell {
    pub id: Uuid,
    /// Optional variable name bound by this cell (e.g. `"g"` or `"v"`).
    pub name: String,
    pub expression: String,
    pub note: String,
    #[serde(skip)]
    pub value: Option<f64>,
    #[serde(skip)]
    pub error: Option<String>,
}

impl ReactiveCell {
    pub fn new(
        name: impl Into<String>,
        expression: impl Into<String>,
        note: impl Into<String>,
    ) -> Self {
        Self {
            id: Uuid::new_v4(),
            name: name.into(),
            expression: expression.into(),
            note: note.into(),
            value: None,
            error: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReactiveSheet {
    pub cells: Vec<ReactiveCell>,
}

impl Default for ReactiveSheet {
    fn default() -> Self {
        let mut s = Self {
            cells: vec![
                ReactiveCell::new("g", "9.81", "Gravity (m/s^2)"),
                ReactiveCell::new("t", "4", "Fall time (s)"),
                ReactiveCell::new("v", "g * t", "Final velocity (m/s)"),
                ReactiveCell::new("h", "0.5 * g * t^2", "Drop height (m)"),
            ],
        };
        s.recompute();
        s
    }
}

impl ReactiveSheet {
    /// Evaluate every reactive cell in order, propagating bound variables downstream.
    pub fn recompute(&mut self) {
        let mut env: Vec<(String, f64)> = Vec::with_capacity(self.cells.len());
        for cell in &mut self.cells {
            let expr_s = cell.expression.trim();
            if expr_s.is_empty() {
                cell.value = None;
                cell.error = None;
                continue;
            }
            match parse_expr(expr_s) {
                Ok(ast) => {
                    let val = ast.eval_with("__unused", 0.0, &env);
                    if val.is_finite() {
                        cell.value = Some(val);
                        cell.error = None;
                        let var = cell.name.trim();
                        if !var.is_empty() {
                            if let Some(slot) = env.iter_mut().find(|(k, _)| k == var) {
                                slot.1 = val;
                            } else {
                                env.push((var.to_owned(), val));
                            }
                        }
                    } else {
                        cell.value = None;
                        cell.error = Some("Undefined variable or non-finite result".to_owned());
                    }
                }
                Err(e) => {
                    cell.value = None;
                    cell.error = Some(e);
                }
            }
        }
    }

    /// Export cells to a valid Jupyter Notebook v4 (`.ipynb`) JSON string.
    pub fn export_ipynb(&self) -> Result<String, String> {
        let cells: Vec<serde_json::Value> = self
            .cells
            .iter()
            .map(|c| {
                let src = if c.name.trim().is_empty() {
                    c.expression.clone()
                } else {
                    format!("{} = {}", c.name.trim(), c.expression.trim())
                };
                let out_txt = c.value.map(|v| format!("{v:.6}")).unwrap_or_default();
                serde_json::json!({
                    "cell_type": "code",
                    "execution_count": 1,
                    "metadata": { "notesys_note": c.note },
                    "source": [format!("{src}\n")],
                    "outputs": if out_txt.is_empty() {
                        serde_json::json!([])
                    } else {
                        serde_json::json!([{
                            "output_type": "execute_result",
                            "execution_count": 1,
                            "data": { "text/plain": [out_txt] },
                            "metadata": {}
                        }])
                    }
                })
            })
            .collect();
        let nb = serde_json::json!({
            "nbformat": 4,
            "nbformat_minor": 5,
            "metadata": {
                "kernelspec": { "display_name": "NoteTypeSys Reactive", "language": "python", "name": "notesys" }
            },
            "cells": cells
        });
        serde_json::to_string_pretty(&nb).map_err(|e| format!("Export .ipynb: {e}"))
    }

    /// Import code & markdown cells from a Jupyter `.ipynb` JSON document.
    pub fn import_ipynb(raw: &str) -> Result<Self, String> {
        let root: serde_json::Value =
            serde_json::from_str(raw).map_err(|e| format!("Invalid .ipynb JSON: {e}"))?;
        let arr = root
            .get("cells")
            .and_then(|v| v.as_array())
            .ok_or_else(|| ".ipynb missing `cells` array".to_owned())?;
        let mut cells = Vec::new();
        for item in arr {
            let src = match item.get("source") {
                Some(serde_json::Value::Array(lines)) => {
                    lines.iter().filter_map(|v| v.as_str()).collect::<String>()
                }
                Some(serde_json::Value::String(s)) => s.clone(),
                _ => continue,
            };
            let trimmed = src.trim();
            if trimmed.is_empty() {
                continue;
            }
            let ctype = item
                .get("cell_type")
                .and_then(|v| v.as_str())
                .unwrap_or("code");
            if ctype == "markdown" {
                cells.push(ReactiveCell::new("", "", trimmed));
            } else if let Some((lhs, rhs)) = trimmed.split_once('=') {
                cells.push(ReactiveCell::new(lhs.trim(), rhs.trim(), ""));
            } else {
                cells.push(ReactiveCell::new("", trimmed, ""));
            }
        }
        let mut sheet = Self { cells };
        sheet.recompute();
        Ok(sheet)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reactive_sheet_propagates_variables_and_ipynb_roundtrips() {
        let sheet = ReactiveSheet::default();
        assert!((sheet.cells[2].value.unwrap() - 39.24).abs() < 1e-4);
        assert!((sheet.cells[3].value.unwrap() - 78.48).abs() < 1e-4);
        let ipynb = sheet.export_ipynb().unwrap();
        let back = ReactiveSheet::import_ipynb(&ipynb).unwrap();
        assert_eq!(back.cells.len(), 4);
        assert!((back.cells[2].value.unwrap() - 39.24).abs() < 1e-4);
    }
}
