use serde::{Deserialize, Serialize};

use super::providers::AIResponseMode;

// Menyimpan konfigurasi model utama dan model cadangan.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelRoute {
    // Provider utama, misalnya TokenMurah.
    pub provider: String,

    // ID model utama.
    pub model: String,

    // Provider cadangan. None berarti tidak ada fallback.
    #[serde(default)]
    pub fallback_provider: Option<String>,

    // ID model cadangan.
    #[serde(default)]
    pub fallback_model: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoutingConfig {
    pub quick: ModelRoute,
    pub conversation: ModelRoute,
    pub deep: ModelRoute,
}

impl RoutingConfig {
    pub fn get_route(&self, mode: AIResponseMode) -> &ModelRoute {
        match mode {
            AIResponseMode::Quick => &self.quick,
            AIResponseMode::Conversation => &self.conversation,
            AIResponseMode::Deep => &self.deep,
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        // Memeriksa konfigurasi untuk setiap mode respons.
        let routes = [
            ("Quick", &self.quick),
            ("Conversation", &self.conversation),
            ("Deep", &self.deep),
        ];

        // Provider yang sudah memiliki adapter.
        let supported_providers = ["tokenmurah"];

        for (mode, route) in routes {
            // Model utama wajib diisi.
            if route.model.trim().is_empty() {
                return Err(format!("Model utama untuk mode {} belum dipilih", mode));
            }

            // Provider utama harus didukung.
            if !supported_providers.contains(&route.provider.as_str()) {
                return Err(format!(
                    "Provider utama '{}' pada mode {} tidak didukung",
                    route.provider, mode
                ));
            }

            // Fallback harus memiliki provider dan model sekaligus,
            // atau keduanya tidak diisi.
            match (&route.fallback_provider, &route.fallback_model) {
                (None, None) => {
                    // Tidak menggunakan fallback.
                }

                (Some(provider), Some(model)) => {
                    // Pastikan provider fallback sudah tersedia.
                    if !supported_providers.contains(&provider.as_str()) {
                        return Err(format!(
                            "Provider fallback '{}' pada mode {} tidak didukung",
                            provider, mode
                        ));
                    }

                    // Model fallback tidak boleh kosong.
                    if model.trim().is_empty() {
                        return Err(format!("Model fallback untuk mode {} belum dipilih", mode));
                    }

                    // Hindari konfigurasi fallback yang sama persis.
                    if provider == &route.provider && model == &route.model {
                        return Err(format!(
                            "Model fallback untuk mode {} tidak boleh sama dengan model utama",
                            mode
                        ));
                    }
                }

                // Salah satu field terisi, tetapi pasangannya kosong.
                _ => {
                    return Err(format!(
                        "Konfigurasi fallback untuk mode {} belum lengkap",
                        mode
                    ));
                }
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_config() -> RoutingConfig {
        RoutingConfig {
            quick: ModelRoute {
                provider: "tokenmurah".to_string(),
                model: "model-quick".to_string(),

                // Belum menggunakan fallback.
                fallback_provider: None,
                fallback_model: None,
            },
            conversation: ModelRoute {
                provider: "tokenmurah".to_string(),
                model: "model-conversation".to_string(),

                // Belum menggunakan fallback.
                fallback_provider: None,
                fallback_model: None,
            },
            deep: ModelRoute {
                provider: "tokenmurah".to_string(),
                model: "model-deep".to_string(),

                // Belum menggunakan fallback.
                fallback_provider: None,
                fallback_model: None,
            },
        }
    }

    #[test]
    fn accepts_valid_configuration() {
        let config = valid_config();

        assert!(config.validate().is_ok());
    }

    #[test]
    fn rejects_empty_model() {
        let mut config = valid_config();
        config.quick.model = "".to_string();

        assert!(config.validate().is_err());
    }

    #[test]
    fn rejects_unsupported_provider() {
        let mut config = valid_config();
        config.deep.provider = "unknown".to_string();

        assert!(config.validate().is_err());
    }

    #[test]
    fn rejects_whitespace_model() {
        let mut config = valid_config();
        config.conversation.model = "   ".to_string();

        assert!(config.validate().is_err());
    }

    #[test]
    fn rejects_unimplemented_providers() {
        let mut config = valid_config();

        config.quick.provider = "openai".to_string();
        assert!(config.validate().is_err());

        config.quick.provider = "gemini".to_string();
        assert!(config.validate().is_err());
    }

    #[test]
    fn rejects_incomplete_fallback_configuration() {
        // Membuat konfigurasi awal yang valid.
        let mut config = valid_config();

        // Provider fallback diisi, tetapi model fallback tidak.
        config.quick.fallback_provider = Some("tokenmurah".to_string());

        // Validasi harus menolak konfigurasi ini.
        assert!(config.validate().is_err());
    }

    #[test]
    fn rejects_unsupported_fallback_provider() {
        // Membuat konfigurasi awal yang valid.
        let mut config = valid_config();

        // Menggunakan provider yang belum tersedia.
        config.quick.fallback_provider = Some("gemini".to_string());

        config.quick.fallback_model = Some("gemini-model".to_string());

        // Validasi harus menolak provider tersebut.
        assert!(config.validate().is_err());
    }

    #[test]
    fn rejects_same_primary_and_fallback_model() {
        // Membuat konfigurasi awal yang valid.
        let mut config = valid_config();

        // Provider dan model fallback sama persis.
        config.quick.fallback_provider = Some("tokenmurah".to_string());

        config.quick.fallback_model = Some("model-quick".to_string());

        // Fallback tidak boleh mengulang model yang sama.
        assert!(config.validate().is_err());
    }
}
