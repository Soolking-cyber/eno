//! `src/app/[lang]/jobs-vietnam-expats/teaching-board.tsx`; unit `gap-pages#2`, note `gap-pages-2.md`.

use eno_base::rental_cities::RentalCity;
use eno_core::cx::Cx;
use eno_core::cx::Error;
use eno_core::district_slug::DistrictScope;
use eno_db::DbTime;
use eno_listings::c_category_category_data::TeachingJobs;
use eno_listings::rental_buildings::RentalBuilding;

#[derive(Clone, Debug, PartialEq)]
pub enum PlaceScope {
    City(&'static RentalCity),
    Building(&'static RentalBuilding),
    District(DistrictScope),
}

pub async fn teaching_jobs(st: &Cx, now: DbTime) -> Result<TeachingJobs, Error> {
    todo!()
}
