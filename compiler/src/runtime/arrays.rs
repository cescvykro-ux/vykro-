#[derive(Debug, Clone, PartialEq)]
pub struct Array {
    shape: Vec<usize>,
    data: Vec<f64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShapeError {
    pub message: String,
}

impl Array {
    pub fn from_shape(shape: Vec<usize>, data: Vec<f64>) -> Result<Self, ShapeError> {
        let expected = shape
            .iter()
            .try_fold(1usize, |total, dimension| total.checked_mul(*dimension))
            .ok_or_else(|| ShapeError {
                message: "array shape overflow".to_string(),
            })?;
        if expected != data.len() {
            return Err(ShapeError {
                message: format!(
                    "shape {:?} requires {} values, found {}",
                    shape,
                    expected,
                    data.len()
                ),
            });
        }
        Ok(Self { shape, data })
    }

    pub fn zeros(shape: Vec<usize>) -> Result<Self, ShapeError> {
        let length = shape
            .iter()
            .try_fold(1usize, |total, dimension| total.checked_mul(*dimension))
            .ok_or_else(|| ShapeError {
                message: "array shape overflow".to_string(),
            })?;
        Ok(Self {
            shape,
            data: vec![0.0; length],
        })
    }

    pub fn shape(&self) -> &[usize] {
        &self.shape
    }

    pub fn data(&self) -> &[f64] {
        &self.data
    }

    pub fn matmul(&self, right: &Array) -> Result<Array, ShapeError> {
        if self.shape.len() != 2 || right.shape.len() != 2 {
            return Err(ShapeError {
                message: "matmul currently requires two-dimensional arrays".to_string(),
            });
        }
        let rows = self.shape[0];
        let inner = self.shape[1];
        let columns = right.shape[1];
        if inner != right.shape[0] {
            return Err(ShapeError {
                message: format!(
                    "cannot multiply shapes {:?} and {:?}",
                    self.shape, right.shape
                ),
            });
        }
        let mut data = vec![0.0; rows * columns];
        for row in 0..rows {
            for column in 0..columns {
                let mut sum = 0.0;
                for index in 0..inner {
                    sum += self.data[row * inner + index] * right.data[index * columns + column];
                }
                data[row * columns + column] = sum;
            }
        }
        Array::from_shape(vec![rows, columns], data)
    }

    pub fn transpose(&self) -> Result<Array, ShapeError> {
        if self.shape.len() != 2 {
            return Err(ShapeError {
                message: "transpose currently requires a two-dimensional array".to_string(),
            });
        }
        let rows = self.shape[0];
        let columns = self.shape[1];
        let mut data = vec![0.0; rows * columns];
        for row in 0..rows {
            for column in 0..columns {
                data[column * rows + row] = self.data[row * columns + column];
            }
        }
        Array::from_shape(vec![columns, rows], data)
    }
}

pub fn mean(values: &[f64]) -> Option<f64> {
    if values.is_empty() {
        None
    } else {
        Some(values.iter().sum::<f64>() / values.len() as f64)
    }
}

pub fn variance(values: &[f64]) -> Option<f64> {
    let mean = mean(values)?;
    if values.is_empty() {
        None
    } else {
        Some(
            values
                .iter()
                .map(|value| (value - mean).powi(2))
                .sum::<f64>()
                / values.len() as f64,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matrix_multiplication_is_numerically_correct() {
        let left = Array::from_shape(vec![2, 3], vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0]).unwrap();
        let right = Array::from_shape(vec![3, 2], vec![7.0, 8.0, 9.0, 10.0, 11.0, 12.0]).unwrap();
        let result = left.matmul(&right).unwrap();
        assert_eq!(result.shape(), &[2, 2]);
        assert_eq!(result.data(), &[58.0, 64.0, 139.0, 154.0]);
    }

    #[test]
    fn rejects_invalid_shapes() {
        assert!(Array::from_shape(vec![2, 2], vec![1.0, 2.0]).is_err());
        let left = Array::zeros(vec![2, 3]).unwrap();
        let right = Array::zeros(vec![2, 2]).unwrap();
        assert!(left.matmul(&right).is_err());
    }

    #[test]
    fn computes_statistics() {
        assert_eq!(mean(&[1.0, 2.0, 3.0]), Some(2.0));
        assert_eq!(variance(&[1.0, 2.0, 3.0]), Some(2.0 / 3.0));
    }
}
