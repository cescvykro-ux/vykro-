#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Activation {
    Linear,
    Sigmoid,
    Relu,
}

impl Activation {
    fn forward(self, value: f64) -> f64 {
        match self {
            Self::Linear => value,
            Self::Sigmoid => 1.0 / (1.0 + (-value).exp()),
            Self::Relu => value.max(0.0),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct DenseLayer {
    pub weights: Vec<Vec<f64>>,
    pub biases: Vec<f64>,
    activation: Activation,
}

impl DenseLayer {
    pub fn new(
        input_size: usize,
        output_size: usize,
        activation: Activation,
    ) -> Result<Self, NeuralError> {
        if input_size == 0 || output_size == 0 {
            return Err(NeuralError {
                message: "dense layer dimensions must be greater than zero".to_string(),
            });
        }
        let mut seed = 123456789u64;
        let weights = (0..output_size)
            .map(|_| {
                (0..input_size)
                    .map(|_| {
                        seed = seed
                            .wrapping_mul(6364136223846793005)
                            .wrapping_add(1442695040888963407);
                        ((seed >> 32) as f64 / u32::MAX as f64) * 0.2 - 0.1
                    })
                    .collect()
            })
            .collect();
        Ok(Self {
            weights,
            biases: vec![0.0; output_size],
            activation,
        })
    }

    pub fn forward(&self, input: &[f64]) -> Result<Vec<f64>, NeuralError> {
        if input.len() != self.weights.first().map(Vec::len).unwrap_or(0) {
            return Err(NeuralError {
                message: "dense layer input size mismatch".to_string(),
            });
        }
        Ok(self
            .weights
            .iter()
            .zip(&self.biases)
            .map(|(weights, bias)| {
                self.activation.forward(
                    weights
                        .iter()
                        .zip(input)
                        .map(|(weight, value)| weight * value)
                        .sum::<f64>()
                        + bias,
                )
            })
            .collect())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NeuralError {
    pub message: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Mlp {
    layers: Vec<DenseLayer>,
}

impl Mlp {
    pub fn new(layers: Vec<DenseLayer>) -> Result<Self, NeuralError> {
        if layers.is_empty() {
            return Err(NeuralError {
                message: "neural network requires at least one dense layer".to_string(),
            });
        }
        Ok(Self { layers })
    }

    pub fn predict(&self, input: &[f64]) -> Result<Vec<f64>, NeuralError> {
        let mut value = input.to_vec();
        for layer in &self.layers {
            value = layer.forward(&value)?;
        }
        Ok(value)
    }

    pub fn train_mse(
        &mut self,
        samples: &[(Vec<f64>, Vec<f64>)],
        epochs: usize,
        learning_rate: f64,
    ) -> Result<Vec<f64>, NeuralError> {
        if samples.is_empty() {
            return Err(NeuralError {
                message: "training requires at least one sample".to_string(),
            });
        }
        if !learning_rate.is_finite() || learning_rate <= 0.0 {
            return Err(NeuralError {
                message: "learning rate must be finite and positive".to_string(),
            });
        }

        let mut losses = Vec::with_capacity(epochs);
        for _ in 0..epochs {
            let mut epoch_loss = 0.0;
            for (input, target) in samples {
                let value = self.predict(input)?;
                if value.len() != target.len() {
                    return Err(NeuralError {
                        message: "training target size mismatch".to_string(),
                    });
                }
                epoch_loss += value
                    .iter()
                    .zip(target)
                    .map(|(actual, expected)| (actual - expected).powi(2))
                    .sum::<f64>()
                    / value.len() as f64;

                let epsilon = 1e-5;
                for layer_index in 0..self.layers.len() {
                    let weight_shape: Vec<(usize, usize)> = self.layers[layer_index]
                        .weights
                        .iter()
                        .enumerate()
                        .flat_map(|(output_index, weights)| {
                            (0..weights.len()).map(move |input_index| (output_index, input_index))
                        })
                        .collect();
                    for (output_index, input_index) in weight_shape {
                        let original = self.layers[layer_index].weights[output_index][input_index];
                        self.layers[layer_index].weights[output_index][input_index] =
                            original + epsilon;
                        let plus = mse_for_network(self, input, target);
                        self.layers[layer_index].weights[output_index][input_index] =
                            original - epsilon;
                        let minus = mse_for_network(self, input, target);
                        self.layers[layer_index].weights[output_index][input_index] =
                            original - learning_rate * (plus - minus) / (2.0 * epsilon);
                    }
                    for bias_index in 0..self.layers[layer_index].biases.len() {
                        let original = self.layers[layer_index].biases[bias_index];
                        self.layers[layer_index].biases[bias_index] = original + epsilon;
                        let plus = mse_for_network(self, input, target);
                        self.layers[layer_index].biases[bias_index] = original - epsilon;
                        let minus = mse_for_network(self, input, target);
                        self.layers[layer_index].biases[bias_index] =
                            original - learning_rate * (plus - minus) / (2.0 * epsilon);
                    }
                }
            }
            losses.push(epoch_loss / samples.len() as f64);
        }
        Ok(losses)
    }
}

fn mse_for_network(network: &Mlp, input: &[f64], target: &[f64]) -> f64 {
    match network.predict(input) {
        Ok(output) => {
            output
                .iter()
                .zip(target)
                .map(|(actual, expected)| (actual - expected).powi(2))
                .sum::<f64>()
                / output.len().max(1) as f64
        }
        Err(_) => f64::MAX,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trains_dense_network_to_learn_linear_target() {
        let hidden = DenseLayer::new(1, 4, Activation::Relu).unwrap();
        let output = DenseLayer::new(4, 1, Activation::Linear).unwrap();
        let mut network = Mlp::new(vec![hidden, output]).unwrap();
        let samples = vec![
            (vec![0.0], vec![0.0]),
            (vec![1.0], vec![2.0]),
            (vec![2.0], vec![4.0]),
        ];
        let losses = network.train_mse(&samples, 300, 0.01).unwrap();
        assert!(losses.last().unwrap() < losses.first().unwrap());
        let prediction = network.predict(&[3.0]).unwrap();
        assert!(prediction[0] > 3.0);
    }

    #[test]
    fn rejects_invalid_network_dimensions() {
        assert!(DenseLayer::new(0, 1, Activation::Linear).is_err());
        assert!(Mlp::new(vec![]).is_err());
    }
}
