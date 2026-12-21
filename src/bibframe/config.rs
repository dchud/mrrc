//! Configuration options for BIBFRAME conversion.
//!
//! This module provides the [`BibframeConfig`] struct, which controls how MARC
//! records are converted to BIBFRAME, and the [`RdfFormat`] serialization formats.

use std::fmt;

/// Output format for RDF serialization.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RdfFormat {
    /// RDF/XML format (application/rdf+xml) - Most compatible with legacy systems
    RdfXml,
    /// JSON-LD format (application/ld+json) - Modern, readable, web-friendly
    #[default]
    JsonLd,
    /// Turtle format (text/turtle) - Compact, human-friendly
    Turtle,
    /// N-Triples format (application/n-triples) - Simple, line-based
    NTriples,
}

impl fmt::Display for RdfFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RdfXml => write!(f, "RDF/XML"),
            Self::JsonLd => write!(f, "JSON-LD"),
            Self::Turtle => write!(f, "Turtle"),
            Self::NTriples => write!(f, "N-Triples"),
        }
    }
}

impl RdfFormat {
    /// Returns the MIME type for this RDF format.
    #[must_use]
    pub const fn mime_type(&self) -> &'static str {
        match self {
            Self::RdfXml => "application/rdf+xml",
            Self::JsonLd => "application/ld+json",
            Self::Turtle => "text/turtle",
            Self::NTriples => "application/n-triples",
        }
    }

    /// Returns the typical file extension for this RDF format.
    #[must_use]
    pub const fn file_extension(&self) -> &'static str {
        match self {
            Self::RdfXml => "rdf",
            Self::JsonLd => "jsonld",
            Self::Turtle => "ttl",
            Self::NTriples => "nt",
        }
    }
}

/// Configuration for BIBFRAME conversion.
///
/// Controls how MARC records are converted to BIBFRAME entities. The output
/// format is chosen when the graph is serialized, with
/// [`RdfGraph::serialize`](super::RdfGraph::serialize).
///
/// # Examples
///
/// ```
/// use mrrc::bibframe::BibframeConfig;
///
/// // Default configuration (blank nodes, authority links, BFLC extensions)
/// let config = BibframeConfig::default();
///
/// // Custom configuration with minted URIs
/// let config = BibframeConfig {
///     base_uri: Some("http://example.org/".into()),
///     link_authorities: false,
///     ..Default::default()
/// };
/// ```
#[derive(Debug, Clone)]
pub struct BibframeConfig {
    // === URI Generation ===
    /// Base URI for generated resources.
    ///
    /// When `Some`, entities are given minted URIs like `{base}/work/{id}`.
    /// When `None` (default), blank nodes are used (`_:work1`, etc.).
    pub base_uri: Option<String>,

    /// Use MARC 001 control number in generated URIs.
    ///
    /// When true, the control number from field 001 is used as the identifier
    /// in generated URIs. When false, a hash-based identifier is generated.
    pub use_control_number: bool,

    /// Identify agents and subjects by their authority URIs.
    ///
    /// When true (default), an agent from a name field (100, 110, 111, 600,
    /// 610, 611, 700, 710, 711, 800, 810, 811) or a subject from 630, 650,
    /// 651, or 655 is the URI node its `$0`, `$1`, or `$w` names, chosen as
    /// the Library of Congress converter marc2bibframe2 chooses it, instead
    /// of a blank node. Agents and places take the `id.loc.gov/rwo/agents/`
    /// URI for an `id.loc.gov` names authority; FAST and GND numbers in `$0`
    /// become FAST and GND URIs; and a `(DLC)` LCCN in `$0` is read as its
    /// `id.loc.gov` URI. Fields without a usable identifier, and name/title
    /// fields (with `$t`), keep a blank node. When false, every agent and
    /// subject is a blank node. See the BIBFRAME conversion guide for the
    /// full rules.
    pub link_authorities: bool,

    // === Output Control ===
    /// Include BFLC (BIBFRAME Library of Congress) extensions.
    ///
    /// BFLC extensions are required for practical LOC compatibility and
    /// provide properties like `bflc:aap` (authorized access point) that
    /// enable better MARC round-trip fidelity.
    pub include_bflc: bool,
}

impl Default for BibframeConfig {
    fn default() -> Self {
        Self {
            base_uri: None,
            use_control_number: true,
            link_authorities: true,
            include_bflc: true,
        }
    }
}

impl BibframeConfig {
    /// Creates a new configuration with default values.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the base URI for generated resources.
    #[must_use]
    pub fn with_base_uri(mut self, uri: impl Into<String>) -> Self {
        self.base_uri = Some(uri.into());
        self
    }

    /// Enables or disables identifying agents and subjects by their
    /// authority URIs (see [`Self::link_authorities`]).
    #[must_use]
    pub const fn with_authority_linking(mut self, enabled: bool) -> Self {
        self.link_authorities = enabled;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_config() {
        let config = BibframeConfig::default();
        assert!(config.base_uri.is_none());
        assert!(config.use_control_number);
        assert!(config.link_authorities);
        assert!(config.include_bflc);
    }

    #[test]
    fn test_builder_pattern() {
        let config = BibframeConfig::new()
            .with_base_uri("http://example.org/")
            .with_authority_linking(false);

        assert_eq!(config.base_uri, Some("http://example.org/".into()));
        assert!(!config.link_authorities);
    }

    #[test]
    fn test_rdf_format_display() {
        assert_eq!(format!("{}", RdfFormat::RdfXml), "RDF/XML");
        assert_eq!(format!("{}", RdfFormat::JsonLd), "JSON-LD");
        assert_eq!(format!("{}", RdfFormat::Turtle), "Turtle");
        assert_eq!(format!("{}", RdfFormat::NTriples), "N-Triples");
    }

    #[test]
    fn test_rdf_format_mime_types() {
        assert_eq!(RdfFormat::RdfXml.mime_type(), "application/rdf+xml");
        assert_eq!(RdfFormat::JsonLd.mime_type(), "application/ld+json");
        assert_eq!(RdfFormat::Turtle.mime_type(), "text/turtle");
        assert_eq!(RdfFormat::NTriples.mime_type(), "application/n-triples");
    }

    #[test]
    fn test_rdf_format_extensions() {
        assert_eq!(RdfFormat::RdfXml.file_extension(), "rdf");
        assert_eq!(RdfFormat::JsonLd.file_extension(), "jsonld");
        assert_eq!(RdfFormat::Turtle.file_extension(), "ttl");
        assert_eq!(RdfFormat::NTriples.file_extension(), "nt");
    }
}
