use aqb_domain::content::KnowledgeStatus;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CategoryFilter {
    pub bank_id: Option<String>,
    pub parent_id: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KnowledgePointFilter {
    pub bank_id: Option<String>,
    pub parent_id: Option<String>,
    pub status: Option<KnowledgeStatus>,
    pub document_id: Option<String>,
    pub q: Option<String>,
    pub include_deleted: bool,
}
