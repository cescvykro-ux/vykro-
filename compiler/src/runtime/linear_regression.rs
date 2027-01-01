use crate::runtime::arrays::Array;
use crate::runtime::dataframe::DataFrame;

#[derive(Debug, Clone, PartialEq)]
pub struct LinearRegression {
    pub coefficients: Vec<f64>,
    pub intercept: f64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegressionError {
    pub message: String,
}

impl LinearRegression {
    pub fn fit(features: &DataFrame, target_name: &str) -> Result<Self, RegressionError> {
        let row_count = features.row_count();
        if row_count == 0 {
            return Err(RegressionError {
                message: "cannot fit a model with no rows".to_string(),
            });
        }
        let targets = features
            .numeric_values(target_name)
            .ok_or_else(|| RegressionError {
                message: format!("unknown target column '{target_name}'"),
            })?;
        if targets.len() != row_count {
            return Err(RegressionError {
                message: "target column contains missing or invalid values".to_string(),
            });
        }

        let feature_names: Vec<String> = features
            .columns()
            .keys()
            .filter(|name| name.as_str() != target_name)
            .cloned()
            .collect();
        if feature_names.is_empty() {
            return Err(RegressionError {
                message: "at least one feature column is required".to_string(),
            });
        }

        let mut matrix = vec![0.0; row_count * (feature_names.len() + 1)];
        for row in 0..row_count {
            matrix[row * (feature_names.len() + 1)] = 1.0;
            for (column, name) in feature_names.iter().enumerate() {
                let value = features
                    .column(name)
                    .and_then(|values| values.get(row).copied())
                    .flatten()
                    .ok_or_else(|| RegressionError {
                        message: format!("feature column '{}' contains missing values", name),
                    })?;
                matrix[row * (feature_names.len() + 1) + column + 1] = value;
            }
        }
        let design = Array::from_shape(vec![row_count, feature_names.len() + 1], matrix).map_err(
            |error| RegressionError {
                message: error.message,
            },
        )?;
        let target =
            Array::from_shape(vec![row_count, 1], targets).map_err(|error| RegressionError {
                message: error.message,
            })?;
        let solution =
            least_squares_qr(&design, &target).map_err(|message| RegressionError { message })?;
        let intercept = solution[0];
        let coefficients = solution[1..].to_vec();
        Ok(Self {
            coefficients,
            intercept,
        })
    }

    pub fn predict(&self, features: &[f64]) -> Result<f64, RegressionError> {
        if features.len() != self.coefficients.len() {
            return Err(RegressionError {
                message: format!(
                    "model expects {} features, found {}",
                    self.coefficients.len(),
                    features.len()
                ),
            });
        }
        Ok(self.intercept
            + features
                .iter()
                .zip(&self.coefficients)
                .map(|(feature, coefficient)| feature * coefficient)
                .sum::<f64>())
    }

    pub fn mean_squared_error(
        &self,
        features: &[Vec<f64>],
        targets: &[f64],
    ) -> Result<f64, RegressionError> {
        if features.len() != targets.len() {
            return Err(RegressionError {
                message: "feature and target row counts differ".to_string(),
            });
        }
        if features.is_empty() {
            return Err(RegressionError {
                message: "cannot evaluate an empty dataset".to_string(),
            });
        }
        let mut squared_error = 0.0;
        for (row, target) in features.iter().zip(targets) {
            let predicted = self.predict(row)?;
            squared_error += (predicted - target).powi(2);
        }
        Ok(squared_error / features.len() as f64)
    }

    pub fn r_squared(
        &self,
        features: &[Vec<f64>],
        targets: &[f64],
    ) -> Result<f64, RegressionError> {
        if features.len() != targets.len() || features.is_empty() {
            return Err(RegressionError {
                message: "R-squared requires matching, non-empty feature and target rows"
                    .to_string(),
            });
        }
        let mean = targets.iter().sum::<f64>() / targets.len() as f64;
        let mut residual = 0.0;
        let mut total = 0.0;
        for (row, target) in features.iter().zip(targets) {
            let predicted = self.predict(row)?;
            residual += (target - predicted).powi(2);
            total += (target - mean).powi(2);
        }
        if total == 0.0 {
            return Ok(if residual == 0.0 { 1.0 } else { 0.0 });
        }
        Ok(1.0 - residual / total)
    }

    pub fn serialize(&self) -> String {
        serde_json::json!({
            "type": "linear_regression",
            "intercept": self.intercept,
            "coefficients": self.coefficients,
        })
        .to_string()
    }

    pub fn deserialize(text: &str) -> Result<Self, RegressionError> {
        let value: serde_json::Value =
            serde_json::from_str(text).map_err(|error| RegressionError {
                message: format!("invalid model JSON: {error}"),
            })?;
        if value.get("type").and_then(|value| value.as_str()) != Some("linear_regression") {
            return Err(RegressionError {
                message: "unsupported model type".to_string(),
            });
        }
        let intercept = value
            .get("intercept")
            .and_then(|value| value.as_f64())
            .ok_or_else(|| RegressionError {
                message: "model JSON has no numeric intercept".to_string(),
            })?;
        let coefficients = value
            .get("coefficients")
            .and_then(|value| value.as_array())
            .ok_or_else(|| RegressionError {
                message: "model JSON has no coefficients array".to_string(),
            })?
            .iter()
            .map(|value| {
                value.as_f64().ok_or_else(|| RegressionError {
                    message: "model coefficient is not numeric".to_string(),
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            coefficients,
            intercept,
        })
    }
}

fn least_squares_qr(design: &Array, target: &Array) -> Result<Vec<f64>, String> {
    let rows = design.shape()[0];
    let columns = design.shape()[1];
    if target.shape() != [rows, 1] {
        return Err("least-squares target shape mismatch".to_string());
    }

    let mut q = vec![0.0; rows * columns];
    let mut r = vec![0.0; columns * columns];
    for column in 0..columns {
        for row in 0..rows {
            q[row * columns + column] = design.data()[row * columns + column];
        }
        for previous in 0..column {
            let mut projection = 0.0;
            for row in 0..rows {
                projection += q[row * columns + previous] * q[row * columns + column];
            }
            r[previous * columns + column] = projection;
            for row in 0..rows {
                q[row * columns + column] -= projection * q[row * columns + previous];
            }
        }

        let norm = (0..rows)
            .map(|row| q[row * columns + column].powi(2))
            .sum::<f64>()
            .sqrt();
        let scale = (0..columns)
            .map(|index| design.data()[index].abs())
            .fold(0.0_f64, f64::max)
            .max(1.0);
        if norm <= f64::EPSILON * scale * (rows as f64).sqrt() {
            return Err("least-squares design matrix is rank deficient".to_string());
        }
        r[column * columns + column] = norm;
        for row in 0..rows {
            q[row * columns + column] /= norm;
        }
    }

    let mut projected = vec![0.0; columns];
    for column in 0..columns {
        for row in 0..rows {
            projected[column] += q[row * columns + column] * target.data()[row];
        }
    }

    let mut solution = vec![0.0; columns];
    for row in (0..columns).rev() {
        let mut value = projected[row];
        for column in row + 1..columns {
            value -= r[row * columns + column] * solution[column];
        }
        let diagonal = r[row * columns + row];
        if diagonal.abs() <= f64::EPSILON {
            return Err("least-squares design matrix is rank deficient".to_string());
        }
        solution[row] = value / diagonal;
    }
    Ok(solution)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::dataframe::DataFrame;

    #[test]
    fn fits_simple_linear_model() {
        let frame = DataFrame::from_csv("x,y\n1,3\n2,5\n3,7\n").unwrap();
        let model = LinearRegression::fit(&frame, "y").unwrap();
        assert!((model.intercept - 1.0).abs() < 1e-9);
        assert!((model.coefficients[0] - 2.0).abs() < 1e-9);
        assert!((model.predict(&[4.0]).unwrap() - 9.0).abs() < 1e-9);
        assert!(
            model
                .mean_squared_error(&[vec![1.0], vec![2.0]], &[3.0, 5.0])
                .unwrap()
                < 1e-12
        );
    }

    #[test]
    fn serializes_and_deserializes_model() {
        let model = LinearRegression {
            intercept: 1.0,
            coefficients: vec![2.0],
        };
        let restored = LinearRegression::deserialize(&model.serialize()).unwrap();
        assert_eq!(model, restored);
    }

    #[test]
    fn rejects_rank_deficient_design() {
        let frame = DataFrame::from_csv("x,z,y\n1,1,3\n2,2,5\n3,3,7\n").unwrap();
        let error = LinearRegression::fit(&frame, "y").unwrap_err();
        assert!(error.message.contains("rank deficient"));
    }
}
