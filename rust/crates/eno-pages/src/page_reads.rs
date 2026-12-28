//! What the marketplace pages read (home, category, brands, handle), not the trips queue; unit `gap-pages#1`, note `gap-pages-1.md`.

use eno_base::guides_registry::Lang;
use eno_base::support_thread::SupportThread;
use eno_core::edition_scope::EditionScope;
use eno_db::Db;
use eno_db::DbTime;
use eno_fetch::storage::Storage;
use eno_guard::ApiError;
use eno_messages::support_desk_list::DeskList;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Counts {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct SupportList {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct SchoolsTabData {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct SchoolsTab {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct AdminCase {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct AdminThread {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct CountName {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct CategoryPage {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct CategoryPageQuery {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct BrandsPage {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct HandlePage {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct HomePage {}

pub async fn page_home(
    db: &Db,
    scope: &EditionScope,
    title_lang: Option<Lang>,
) -> Result<HomePage, ApiError> {
    todo!()
}

pub async fn page_handle(
    db: &Db,
    scope: &EditionScope,
    raw: &str,
) -> Result<Option<HandlePage>, ApiError> {
    todo!()
}

pub async fn page_brands(db: &Db, scope: &EditionScope) -> Result<BrandsPage, ApiError> {
    todo!()
}

pub async fn page_category(
    db: &Db,
    scope: &EditionScope,
    slug: &str,
    q: CategoryPageQuery,
) -> Result<CategoryOutcome, ApiError> {
    todo!()
}

#[derive(Clone, Debug)]
pub enum CategoryOutcome {
    Page(Box<CategoryPage>),
    PastLast { last_page: u32 },
    NotFound,
}

pub async fn admin_counts(db: &Db, of: &[CountName]) -> Result<Counts, ApiError> {
    todo!()
}

pub async fn admin_conversation(db: &Db, id: &str) -> Result<Option<AdminThread>, ApiError> {
    todo!()
}

pub async fn admin_dispute(
    db: &Db,
    store: &Storage,
    id: &str,
) -> Result<Option<AdminCase>, ApiError> {
    todo!()
}

pub async fn admin_schools(
    db: &Db,
    tab: SchoolsTab,
    now: DbTime,
) -> Result<SchoolsTabData, ApiError> {
    todo!()
}

pub async fn support_list(
    db: &Db,
    tab: DeskList,
    open: Option<&str>,
) -> Result<SupportList, ApiError> {
    todo!()
}

pub async fn support_open(db: &Db, id: &str) -> Result<Option<SupportThread>, ApiError> {
    todo!()
}
