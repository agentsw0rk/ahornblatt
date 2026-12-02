//! Error messages that name the cause: kube and hyper hide it in the source chain.

use std::error::Error;

/// The text of `error` followed by its sources, joined by `": "`. A source whose text the text so
/// far already contains is skipped (kube and hyper often repeat the cause in the wrapper).
pub(crate) fn with_causes(error: &(dyn Error + 'static)) -> String {
    let mut text = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        let part = cause.to_string();
        if !part.is_empty() && !text.contains(&part) {
            text.push_str(": ");
            text.push_str(&part);
        }
        source = cause.source();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fmt;

    #[derive(Debug)]
    struct Link(&'static str, Option<Box<Link>>);

    impl fmt::Display for Link {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str(self.0)
        }
    }

    impl Error for Link {
        fn source(&self) -> Option<&(dyn Error + 'static)> {
            self.1.as_deref().map(|link| link as &(dyn Error + 'static))
        }
    }

    #[test]
    fn the_whole_chain_is_shown_without_repeating_a_source() {
        let chain = Link(
            "client error (Connect)",
            Some(Box::new(Link(
                "tcp connect error: Connection refused (os error 111)",
                Some(Box::new(Link("Connection refused (os error 111)", None))),
            ))),
        );
        assert_eq!(
            with_causes(&chain),
            "client error (Connect): tcp connect error: Connection refused (os error 111)"
        );
    }
}
