use std::{
    collections::{HashMap, HashSet},
    env,
    error::Error,
};

use serde_json::json;
use serenity::all::*;
use translators::{GoogleTranslator, Translator};
use url::Url;
use wana_kana::ConvertJapanese;

struct Handler {
    translator: GoogleTranslator,
    languages: HashSet<String>,
    channels: HashMap<String, u64>,
    webhooks: HashMap<String, Url>,
    features: HashMap<String, HashSet<String>>,
}

impl Handler {
    fn has_feature(&self, language: &str, feature: &str) -> bool {
        self.features
            .get(language)
            .map_or(false, |features| features.contains(feature))
    }
}

#[async_trait]
impl EventHandler for Handler {
    async fn message(&self, ctx: Context, msg: Message) {
        if msg.author.bot {
            return;
        }

        let Some(language) = self
            .channels
            .iter()
            .find(|(_, id)| **id == msg.channel_id.get())
            .map(|(lang, _)| lang.clone())
        else {
            // eprintln!("Failed to get language");
            return;
        };

        let react_warning = || async {
            let _ = msg
                .react(&ctx.http, ReactionType::Unicode("⚠️".to_string()))
                .await;
        };

        let mut content = msg.content.trim().to_string();
        if content.is_empty() {
            eprintln!("Message content is empty");
            react_warning().await;
            return;
        }

        if self.has_feature(&language, "in-romaji") {
            content = content.to_kana();
        }

        for target_language in self
            .languages
            .iter()
            .filter(|&lang| lang != &language)
            .map(String::as_str)
        {
            let Some(target_webhook_url) = self.webhooks.get(target_language) else {
                eprintln!("Failed to get language webhook");
                react_warning().await;
                continue;
            };

            let Ok(mut translation) = self
                .translator
                .translate_async(&content, &language, target_language)
                .await
            else {
                eprintln!("Failed to translate");
                react_warning().await;
                continue;
            };

            if translation.is_empty() {
                eprintln!("Translated text is empty");
                react_warning().await;
                continue;
            }

            let Some((target_webhook_id, target_webhook_token)) = parse_webhook(target_webhook_url)
            else {
                eprintln!("Failed to parse webhook");
                react_warning().await;
                continue;
            };

            if self.has_feature(target_language, "out-romaji") {
                translation.push_str(format!("\n-# {}", translation.to_romaji()).as_str());
            }

            if ctx
                .http
                .execute_webhook(
                    target_webhook_id,
                    None,
                    target_webhook_token,
                    false,
                    Vec::new(),
                    &json!({
                        "content": translation,
                        "username": msg.author.display_name(),
                        "avatar_url": msg.author.avatar_url().unwrap_or_else(|| msg.author.default_avatar_url()),
                        "allowed_mentions": {
                            "users": [],
                            "roles": [],
                            "everyone": false,
                        },
                    }),
                )
                .await
                .is_err()
            {
                eprintln!("Failed to execute webhook");
                react_warning().await;
                continue;
            }
        }
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let _ = dotenv::dotenv();
    let token = env::var("DISCORD_TOKEN")?;

    let languages = env::var("DISCORD_LANGUAGES")?
        .split(",")
        .map(str::to_string)
        .collect::<HashSet<String>>();

    let channels = languages
        .iter()
        .map(|lang| {
            Ok((
                lang.clone(),
                env::var(format!("DISCORD_CHANNEL_{}", lang.to_uppercase()))?.parse::<u64>()?,
            ))
        })
        .collect::<Result<_, Box<dyn Error>>>()?;

    let webhooks = languages
        .iter()
        .map(|lang| {
            Ok((
                lang.clone(),
                env::var(format!("DISCORD_WEBHOOK_{}", lang.to_uppercase()))?.parse::<Url>()?,
            ))
        })
        .collect::<Result<_, Box<dyn Error>>>()?;

    let features = languages
        .iter()
        .map(|lang| {
            Ok((
                lang.clone(),
                env::var(format!("DISCORD_FEATURES_{}", lang.to_uppercase()))?
                    .split(",")
                    .map(str::to_string)
                    .collect(),
            ))
        })
        .collect::<Result<_, Box<dyn Error>>>()?;

    let mut client = Client::builder(
        &token,
        GatewayIntents::GUILD_MESSAGES | GatewayIntents::MESSAGE_CONTENT,
    )
    .event_handler(Handler {
        translator: GoogleTranslator::default(),
        languages: languages,
        channels: channels,
        webhooks: webhooks,
        features: features,
    })
    .await?;

    client.start().await?;
    Ok(())
}
