//! Agrupamento de mensagens em conversas (ADR 0011).
//!
//! Regra: duas mensagens estão na mesma conversa se houver um caminho entre
//! elas pelos identificadores (Message-ID próprio, In-Reply-To e References),
//! inclusive por um ancestral que não foi baixado. É a parte de "ligação" do
//! algoritmo de Jamie Zawinski, sem a junção por assunto: assunto igual não
//! prova que duas mensagens pertencem à mesma conversa.
//!
//! Puro e determinístico: a mesma entrada, em qualquer ordem, dá os mesmos
//! grupos e as mesmas chaves.

use std::collections::HashMap;

/// Uma mensagem a agrupar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// Message-ID sem `<>`, se houver.
    pub message_id: Option<String>,
    /// References e In-Reply-To, na ordem do cabeçalho (o primeiro de
    /// References costuma ser a raiz da conversa).
    pub refs: Vec<String>,
    /// Data usada para escolher a mensagem mais antiga (segundos Unix).
    pub date: i64,
    /// Identificador estável do chamador, usado quando não há Message-ID.
    pub fallback: String,
}

/// Uma conversa: chave estável e índices das mensagens na entrada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thread {
    pub key: String,
    /// Índices em `items`, da mais antiga para a mais recente.
    pub members: Vec<usize>,
}

/// Conjuntos disjuntos (union-find) com compressão de caminho.
struct Dsu(Vec<usize>);

impl Dsu {
    fn add(&mut self) -> usize {
        let n = self.0.len();
        self.0.push(n);
        n
    }
    fn find(&mut self, mut x: usize) -> usize {
        while self.0[x] != x {
            self.0[x] = self.0[self.0[x]];
            x = self.0[x];
        }
        x
    }
    fn union(&mut self, a: usize, b: usize) {
        let (a, b) = (self.find(a), self.find(b));
        if a != b {
            self.0[a.max(b)] = a.min(b);
        }
    }
}

/// Agrupa as mensagens. A chave de cada conversa vem da mensagem mais antiga
/// (data, depois chave própria): a raiz que ela cita em References, senão o
/// próprio Message-ID, senão `local:<fallback>`. Respostas novas não mudam a
/// chave; só uma mensagem mais antiga que chegue depois pode mudá-la.
pub fn thread(items: &[Item]) -> Vec<Thread> {
    let mut dsu = Dsu(Vec::with_capacity(items.len() * 2));
    let item_node: Vec<usize> = items.iter().map(|_| dsu.add()).collect();
    let mut id_node: HashMap<&str, usize> = HashMap::new();
    for (i, it) in items.iter().enumerate() {
        for id in it.message_id.iter().chain(it.refs.iter()) {
            let n = *id_node.entry(id.as_str()).or_insert_with(|| dsu.add());
            dsu.union(item_node[i], n);
        }
    }

    let mut groups: HashMap<usize, Vec<usize>> = HashMap::new();
    for (i, &n) in item_node.iter().enumerate() {
        groups.entry(dsu.find(n)).or_default().push(i);
    }
    let own_key = |i: usize| -> &str {
        items[i]
            .message_id
            .as_deref()
            .unwrap_or(items[i].fallback.as_str())
    };
    let mut out: Vec<Thread> = groups
        .into_values()
        .map(|mut members| {
            members.sort_by(|&a, &b| {
                items[a]
                    .date
                    .cmp(&items[b].date)
                    .then_with(|| own_key(a).cmp(own_key(b)))
                    .then_with(|| a.cmp(&b))
            });
            let first = &items[members[0]];
            let key = first
                .refs
                .first()
                .or(first.message_id.as_ref())
                .cloned()
                .unwrap_or_else(|| format!("local:{}", first.fallback));
            Thread { key, members }
        })
        .collect();
    out.sort_by(|a, b| a.key.cmp(&b.key));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn it(id: Option<&str>, refs: &[&str], date: i64, fb: &str) -> Item {
        Item {
            message_id: id.map(str::to_string),
            refs: refs.iter().map(|s| s.to_string()).collect(),
            date,
            fallback: fb.into(),
        }
    }

    fn groups(items: &[Item]) -> Vec<(String, Vec<String>)> {
        thread(items)
            .into_iter()
            .map(|t| {
                (
                    t.key,
                    t.members
                        .iter()
                        .map(|&i| items[i].fallback.clone())
                        .collect(),
                )
            })
            .collect()
    }

    #[test]
    fn replies_join_by_in_reply_to_and_references() {
        let items = vec![
            it(Some("a"), &[], 10, "A"),
            it(Some("b"), &["a"], 20, "B"),
            it(Some("c"), &["a", "b"], 30, "C"),
            it(Some("x"), &[], 15, "X"),
        ];
        assert_eq!(
            groups(&items),
            vec![
                ("a".into(), vec!["A".into(), "B".into(), "C".into()]),
                ("x".into(), vec!["X".into()]),
            ]
        );
    }

    #[test]
    fn missing_ancestor_still_links_siblings() {
        // A raiz "r" nunca foi baixada; as duas respostas a citam.
        let items = vec![
            it(Some("b"), &["r"], 20, "B"),
            it(Some("c"), &["r", "b"], 30, "C"),
        ];
        assert_eq!(
            groups(&items),
            vec![("r".into(), vec!["B".into(), "C".into()])]
        );
    }

    #[test]
    fn same_subject_without_ids_is_not_merged() {
        let items = vec![it(None, &[], 1, "e1"), it(None, &[], 2, "e2")];
        assert_eq!(
            groups(&items),
            vec![
                ("local:e1".into(), vec!["e1".into()]),
                ("local:e2".into(), vec!["e2".into()]),
            ]
        );
    }

    #[test]
    fn duplicated_message_id_lands_in_one_thread() {
        let items = vec![
            it(Some("m"), &[], 5, "local"),
            it(Some("m"), &[], 5, "server"),
        ];
        assert_eq!(thread(&items).len(), 1);
    }

    #[test]
    fn order_of_input_does_not_change_result() {
        let a = vec![
            it(Some("a"), &[], 10, "A"),
            it(Some("b"), &["a"], 20, "B"),
            it(Some("z"), &["q"], 5, "Z"),
            it(Some("q"), &[], 1, "Q"),
        ];
        let mut b = a.clone();
        b.reverse();
        assert_eq!(groups(&a), groups(&b));
    }

    #[test]
    fn key_is_stable_when_replies_arrive() {
        let mut items = vec![it(Some("a"), &[], 10, "A")];
        let k1 = thread(&items)[0].key.clone();
        items.push(it(Some("b"), &["a"], 20, "B"));
        items.push(it(Some("c"), &["a", "b"], 30, "C"));
        assert_eq!(thread(&items)[0].key, k1);
    }
}
