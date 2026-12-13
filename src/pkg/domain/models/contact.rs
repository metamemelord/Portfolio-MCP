use email_address::{EmailAddress, Options};

pub struct ContactMessage {
    name: String,
    email: EmailAddress,
    message: String,
}

impl ContactMessage {
    pub fn new(name: String, email: &str, message: String) -> Result<Self, &'static str> {
        if name.trim().is_empty() {
            return Err("Name is required.");
        }
        if message.trim().is_empty() {
            return Err("Message is required.");
        }

        let options = Options::default()
            .with_minimum_sub_domains(2)
            .without_display_text();
        let email = EmailAddress::parse_with_options(email.trim(), options)
            .map_err(|_| "Provide a valid email address.")?;

        Ok(Self {
            name,
            email,
            message,
        })
    }

    pub fn name(&self) -> &str {
        self.name.trim()
    }

    pub fn username(&self) -> &str {
        self.name()
    }

    pub fn email(&self) -> &str {
        self.email.as_ref()
    }

    pub fn message(&self) -> &str {
        &self.message
    }
}
