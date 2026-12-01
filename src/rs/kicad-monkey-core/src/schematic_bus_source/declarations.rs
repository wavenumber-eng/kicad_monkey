//! Original bus_alias input declarations; not effective alias lookup/expansion.
use super::*;
use crate::sexpr::{Sexp, parse};

#[derive(Clone, Debug)]
pub struct SchematicBusAliasDeclarationRecord<'a> {
    pub selector: SchematicBusSourceSelector,
    pub form: SchematicSourceForm<'a>,
    pub name: Result<String, SourceBundleError>,
    pub member_expressions: Result<Vec<String>, SourceBundleError>,
}

/// Immutable receipt tied to this exact original document allocation. Original
/// order and malformed slots survive; no native UUID/geometry is fabricated.
#[derive(Debug)]
pub struct SchematicBusAliasDeclarations<'a> {
    source: &'a str,
    records: Vec<SchematicBusAliasDeclarationRecord<'a>>,
}
impl SchematicBusAliasDeclarations<'_> {
    pub fn belongs_to(&self, document: &SchematicDocument) -> bool {
        self.source.len() == document.source().len()
            && std::ptr::eq(self.source.as_ptr(), document.source().as_ptr())
    }
    pub fn records(&self) -> &[SchematicBusAliasDeclarationRecord<'_>] {
        &self.records
    }
}
fn values(form: &Sexp) -> &[Sexp] {
    match form {
        Sexp::List(v) => v,
        _ => &[],
    }
}
fn literal(value: Option<&Sexp>) -> Option<&str> {
    match value {
        Some(Sexp::Atom(v) | Sexp::Quoted(v)) => Some(v),
        _ => None,
    }
}

impl SchematicDocument {
    /// Capture only explicit root declarations, including empty/conflicting/
    /// duplicate/cyclic expressions as raw authored input. Opens no context.
    #[allow(
        clippy::too_many_lines,
        reason = "bus alias declaration capture validates raw root forms and cyclic/duplicate cases explicitly"
    )]
    pub fn bus_alias_declarations(
        &self,
        limits: SchematicBusSourceLimits,
    ) -> Result<SchematicBusAliasDeclarations<'_>, SourceBundleError> {
        let (source, path) = (self.source(), self.source_path());
        let mut budget = Budget::new(limits, path);
        budget.preflight(source)?;
        budget.scan(
            source
                .len()
                .checked_mul(2)
                .ok_or_else(|| resource(path, "alias inventory scan overflow"))?,
        )?;
        // Conservative root workspace is charged before structural span storage,
        // even for a caller selecting a very small storage cap.
        let mut depth = 0usize;
        for token in Lexer::new(source) {
            let token = token.map_err(|e| sexpr_error(path, e))?;
            budget.work(1)?;
            match token.kind {
                TokenKind::Left => {
                    depth += 1;
                    if depth == 2 {
                        budget.slots(4)?;
                    }
                }
                TokenKind::Right => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
        let spans = scan_form_spans(
            source,
            &Selector {
                heads: Some(BTreeSet::from(["bus_alias".into()])),
                min_depth: Some(1),
                max_depth: Some(1),
                ..Default::default()
            },
        )
        .map_err(|e| sexpr_error(path, e))?;
        budget.slots(
            spans
                .len()
                .checked_mul(4)
                .ok_or_else(|| resource(path, "alias row storage overflow"))?,
        )?;
        budget.work(spans.len())?;
        let mut records = Vec::new();
        records
            .try_reserve_exact(spans.len())
            .map_err(|_| resource(path, "alias record allocation failed"))?;
        for (ordinal, span) in spans.into_iter().enumerate() {
            let text = &source[span.range.clone()];
            budget.scan(
                text.len()
                    .checked_mul(4)
                    .ok_or_else(|| resource(path, "alias scan overflow"))?,
            )?;
            // Charge selected AST, decoded string/member vectors and work before
            // allocating them. Huge numeric ranges stay one literal expression.
            let mut tokens = 0usize;
            for token in Lexer::new(text) {
                token.map_err(|e| sexpr_error(path, e))?;
                tokens = tokens
                    .checked_add(1)
                    .ok_or_else(|| resource(path, "alias token count overflow"))?;
            }
            budget.slots(
                tokens
                    .checked_mul(4)
                    .ok_or_else(|| resource(path, "alias token storage overflow"))?,
            )?;
            budget.work(
                text.len()
                    .checked_add(tokens)
                    .ok_or_else(|| resource(path, "alias work overflow"))?,
            )?;
            let parsed=facet(parse(text).map_err(|e|sexpr_error(path,e)).and_then(|form|{
                if !matches!(values(&form).first(),Some(Sexp::Atom(head)) if head=="bus_alias"){
                    return Err(content(path,"alias root requires the bare native bus_alias role"));
                }
                Ok(form)
            }))?;
            let name = facet(parsed.as_ref().map_err(Clone::clone).and_then(|form| {
                literal(values(form).get(1))
                    .map(str::to_owned)
                    .ok_or_else(|| {
                        content(path, "alias declaration requires an authored name string")
                    })
            }))?;
            let member_expressions=facet(parsed.as_ref().map_err(Clone::clone).and_then(|form|{
                let row=values(form);
                if row.len()!=3{
                    return Err(content(path,"alias declaration requires exactly one members form and no competing fields"));
                }
                let members=values(&row[2]);
                if !matches!(members.first(),Some(Sexp::Atom(head)) if head=="members"){
                    return Err(content(path,"alias declaration requires the bare native members role"));
                }
                let mut out=Vec::new();
                out.try_reserve_exact(members.len()-1).map_err(|_|resource(path,"alias member storage allocation failed"))?;
                for member in members.iter().skip(1){
                    out.push(literal(Some(member)).ok_or_else(||content(path,"alias member must be a decoded authored string, not a nested form"))?.to_owned());
                }
                Ok(out)
            }))?;
            records.push(SchematicBusAliasDeclarationRecord {
                selector: SchematicBusSourceSelector {
                    kind: SchematicBusSourceKind::Alias,
                    ordinal,
                },
                form: SchematicSourceForm {
                    ordinal,
                    source_range: span.range,
                    source: text,
                },
                name,
                member_expressions,
            });
        }
        Ok(SchematicBusAliasDeclarations { source, records })
    }
}
