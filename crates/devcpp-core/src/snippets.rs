//! Editable code snippets — the model behind Dev-C++'s
//! "Editor Options → Snippets" list and the "Insert Snippet" menu.

use serde::{Deserialize, Serialize};

/// One named block of code inserted verbatim at the cursor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snippet {
    /// Label shown in the Insert Snippet menu.
    pub name: String,
    /// Code inserted at the cursor.
    pub code: String,
}

/// The snippets every fresh profile starts with, mirroring the handful of
/// boilerplate blocks Dev-C++ ships in its "Default Insert" list.
#[must_use]
pub fn default_snippets() -> Vec<Snippet> {
    vec![
        Snippet {
            name: "main function".to_string(),
            code: "int main(int argc, char* argv[]) {\n\treturn 0;\n}\n".to_string(),
        },
        Snippet {
            name: "if statement".to_string(),
            code: "if (condition) {\n\t\n}".to_string(),
        },
        Snippet {
            name: "for loop".to_string(),
            code: "for (size_t i = 0; i < count; ++i) {\n\t\n}".to_string(),
        },
        Snippet {
            name: "while loop".to_string(),
            code: "while (condition) {\n\t\n}".to_string(),
        },
        Snippet {
            name: "switch".to_string(),
            code: "switch (value) {\ncase 0:\n\tbreak;\ndefault:\n\tbreak;\n}".to_string(),
        },
        Snippet {
            name: "class skeleton".to_string(),
            code: "class Name {\npublic:\n\tName();\n\t~Name();\n};".to_string(),
        },
        Snippet {
            name: "include guard".to_string(),
            code: "#ifndef NAME_H\n#define NAME_H\n\n#endif // NAME_H".to_string(),
        },
        Snippet {
            name: "function".to_string(),
            code: "int function_name() {\n\treturn 0;\n}".to_string(),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_snippets_are_not_empty() {
        let snippets = default_snippets();
        assert!(!snippets.is_empty());
        for snippet in &snippets {
            assert!(!snippet.name.is_empty());
            assert!(!snippet.code.is_empty());
        }
    }

    #[test]
    fn default_snippet_names_are_unique() {
        let snippets = default_snippets();
        let mut names: Vec<&str> = snippets.iter().map(|s| s.name.as_str()).collect();
        let before = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(before, names.len());
    }

    #[test]
    fn snippets_round_trip_through_toml() {
        let toml_str = toml::to_string(&default_snippets()[0]).expect("serialize");
        let back: Snippet = toml::from_str(&toml_str).expect("deserialize");
        assert_eq!(back, default_snippets()[0]);
    }
}
