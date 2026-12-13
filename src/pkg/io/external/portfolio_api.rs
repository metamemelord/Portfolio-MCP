use std::{env, time::Duration};

use chrono::{SecondsFormat, Utc};
use reqwest::{Client, StatusCode, header::ACCEPT};
use serde::Serialize;
use serde_json::value::RawValue;
use thiserror::Error;

use crate::pkg::domain::models::{contact::ContactMessage, portfolio::PORTFOLIO_WEBSITE_URL};

#[derive(Clone)]
pub struct PortfolioApi {
    client: Client,
    base_url: String,
}

#[derive(Debug, Error)]
pub enum PortfolioError {
    #[error("The portfolio API could not be reached or its response could not be read.")]
    Request(#[from] reqwest::Error),
    #[error("The portfolio API returned HTTP {0}.")]
    Status(StatusCode),
    #[error("The portfolio API did not return valid JSON.")]
    InvalidJson(#[from] serde_json::Error),
    #[error("The portfolio API did not return UTF-8.")]
    InvalidUtf8(#[from] std::string::FromUtf8Error),
}

#[derive(Serialize)]
struct EmailForm<'a> {
    name: String,
    email: &'a str,
    datetime: String,
    body: String,
}

impl PortfolioApi {
    pub fn new(base_url: &str) -> Result<Self, reqwest::Error> {
        let client = Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(20))
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .build()?;
        Ok(Self {
            client,
            base_url: base_url.trim_end_matches('/').to_owned(),
        })
    }

    pub(crate) async fn read(&self, path: &str) -> Result<String, PortfolioError> {
        let response = self
            .client
            .get(format!("{}/{path}", self.base_url))
            .header(ACCEPT, "application/json")
            .send()
            .await?;
        if !response.status().is_success() {
            return Err(PortfolioError::Status(response.status()));
        }

        let body = String::from_utf8(response.bytes().await?.into())?;
        serde_json::from_str::<&RawValue>(&body)?;
        Ok(body)
    }

    pub(crate) async fn send_contact(
        &self,
        contact: &ContactMessage,
    ) -> Result<(), PortfolioError> {
        // The site interpolates these fields into the HTML email body.
        let form = EmailForm {
            name: escape_html_text(contact.name()),
            email: contact.email(),
            datetime: Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true),
            body: escape_html_text(contact.message()),
        };
        let response = self
            .client
            .post(format!("{}/email", self.base_url))
            .form(&form)
            .send()
            .await?;

        if response.status() != StatusCode::OK {
            return Err(PortfolioError::Status(response.status()));
        }
        Ok(())
    }
}

pub fn portfolio_root_url() -> String {
    env::var("PORTFOLIO_URL")
        .unwrap_or_else(|_| PORTFOLIO_WEBSITE_URL.into())
        .trim_end_matches('/')
        .to_owned()
}

pub fn portfolio_api_url() -> String {
    format!("{}/api", portfolio_root_url())
}

fn escape_html_text(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::portfolio_api_url;
    use std::env;

    #[test]
    fn portfolio_api_url_uses_environment() {
        unsafe { env::set_var("PORTFOLIO_URL", "https://portfolio.example/") };
        assert_eq!(portfolio_api_url(), "https://portfolio.example/api");
    }
}
