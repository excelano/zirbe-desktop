// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

pub struct Brand {
    pub names: &'static [&'static str],
    pub domains: &'static [&'static str],
}

pub const BRANDS: &[Brand] = &[
    Brand {
        names: &["DocuSign"],
        domains: &["docusign.com", "docusign.net"],
    },
    Brand {
        names: &[
            "Microsoft",
            "Office 365",
            "Outlook",
            "SharePoint",
            "OneDrive",
        ],
        domains: &[
            "microsoft.com",
            "office.com",
            "office365.com",
            "microsoft365.com",
            "microsoftonline.com",
            "sharepoint.com",
            "onedrive.com",
        ],
    },
    Brand {
        names: &["PayPal"],
        domains: &["paypal.com"],
    },
    Brand {
        names: &["Amazon"],
        domains: &[
            "amazon.com",
            "amazon.co.uk",
            "amazon.ca",
            "amazon.de",
            "amazon.fr",
            "amazon.co.jp",
            "amazon.com.au",
        ],
    },
    Brand {
        names: &["Apple", "iCloud"],
        domains: &["apple.com"],
    },
    Brand {
        names: &["Netflix"],
        domains: &["netflix.com"],
    },
    Brand {
        names: &["Wells Fargo"],
        domains: &["wellsfargo.com"],
    },
    Brand {
        names: &["Chase"],
        domains: &["chase.com", "jpmorgan.com"],
    },
    Brand {
        names: &["Bank of America"],
        domains: &["bankofamerica.com", "bofa.com"],
    },
    Brand {
        names: &["FedEx"],
        domains: &["fedex.com"],
    },
    Brand {
        names: &["UPS"],
        domains: &["ups.com"],
    },
    Brand {
        names: &["USPS"],
        domains: &["usps.com", "usps.gov"],
    },
    Brand {
        names: &["DHL"],
        domains: &["dhl.com"],
    },
    Brand {
        names: &["Norton"],
        domains: &["norton.com", "nortonlifelock.com"],
    },
    Brand {
        names: &["McAfee"],
        domains: &["mcafee.com"],
    },
    Brand {
        names: &["Geek Squad"],
        domains: &["geeksquad.com", "bestbuy.com"],
    },
    Brand {
        names: &["Coinbase"],
        domains: &["coinbase.com"],
    },
    Brand {
        names: &["Google"],
        domains: &["google.com"],
    },
    Brand {
        names: &["Adobe"],
        domains: &["adobe.com"],
    },
    Brand {
        names: &["Dropbox"],
        domains: &["dropbox.com", "dropboxmail.com"],
    },
    Brand {
        names: &["IRS"],
        domains: &["irs.gov"],
    },
    Brand {
        names: &["Walmart"],
        domains: &["walmart.com"],
    },
    Brand {
        names: &["Costco"],
        domains: &["costco.com"],
    },
    Brand {
        names: &["AT&T"],
        domains: &["att.com", "att.net"],
    },
    Brand {
        names: &["Verizon"],
        domains: &["verizon.com", "verizonwireless.com"],
    },
    Brand {
        names: &["Xfinity", "Comcast"],
        domains: &["xfinity.com", "comcast.com", "comcast.net"],
    },
    Brand {
        names: &["Zelle"],
        domains: &["zellepay.com"],
    },
    Brand {
        names: &["Venmo"],
        domains: &["venmo.com"],
    },
    Brand {
        names: &["Cash App"],
        domains: &["cash.app", "square.com", "squareup.com"],
    },
    Brand {
        names: &["Namecheap"],
        domains: &["namecheap.com"],
    },
    Brand {
        names: &["GoDaddy"],
        domains: &["godaddy.com"],
    },
];

#[cfg(test)]
mod tests {
    use super::BRANDS;
    use crate::broad::FREE_MAIL;

    #[test]
    fn no_brand_claims_a_free_mail_service() {
        for brand in BRANDS {
            for domain in brand.domains {
                assert!(!FREE_MAIL.contains(domain), "{domain}");
            }
        }
    }
}
