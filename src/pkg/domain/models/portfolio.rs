pub const PORTFOLIO_WEBSITE_URL: &str = "https://gaurav.dev";

pub struct PortfolioResource {
    pub name: &'static str,
    pub description: &'static str,
}

pub const PUBLIC_RESOURCES: &[PortfolioResource] = &[
    PortfolioResource {
        name: "profile",
        description: "Gaurav's profile and current occupation.",
    },
    PortfolioResource {
        name: "experiences",
        description: "Work experience, most recent first.",
    },
    PortfolioResource {
        name: "socials",
        description: "Gaurav's social media links.",
    },
    PortfolioResource {
        name: "technologies",
        description: "Technologies listed on Gaurav's portfolio.",
    },
    PortfolioResource {
        name: "repos",
        description: "Gaurav's GitHub repositories.",
    },
    PortfolioResource {
        name: "blogs",
        description: "Gaurav's professional Medium posts listed in his portfolio.",
    },
    PortfolioResource {
        name: "wordpress",
        description: "Posts from Gaurav's personal blog on WordPress.",
    },
];
