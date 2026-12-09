/**
 * The questions people put to an AI assistant about Vietnam that the page shows (the plaza in "How it works" and the shop demo),
 * one per aisle eno has, with the category each opens on eno.vn and the 3D tile that stands for it. Illustrations of what an
 * assistant connected to eno does, never quotes of real users. The copy is the 2026-12-09 set the gate already read.
 */
type Tr = (en: string, vi: string) => string
export type Ask = { key: string; tile: string; q: string; cat: string; catName: string }

export function asksOf(tr: Tr): Ask[] {
  return [
    { key: 'rent', tile: 'pz-rent', q: tr('A shophouse to rent for a café in District 3', 'Nhà phố cho thuê mở quán cà phê ở Quận 3'), cat: 'rentals', catName: tr('Rentals', 'Cho thuê') },
    { key: 'phone', tile: 'pz-phone', q: tr('A used iPhone 15 in Hanoi, unlocked, under 15 million', 'iPhone 15 cũ ở Hà Nội, quốc tế, dưới 15 triệu'), cat: 'electronics', catName: tr('Electronics', 'Điện tử') },
    { key: 'moto', tile: 'pz-moto', q: tr('A scooter to rent for a month in Da Nang', 'Thuê xe máy một tháng ở Đà Nẵng'), cat: 'vehicles', catName: tr('Vehicles', 'Xe cộ') },
    { key: 'cafe', tile: 'pz-cafe', q: tr('Robusta beans wholesale, 60 kg bags, from Dak Lak', 'Cà phê Robusta sỉ, bao 60 kg, từ Đắk Lắk'), cat: 'food-drink', catName: tr('Food', 'Thực phẩm') },
    { key: 'lantern', tile: 'pz-lantern', q: tr('Hội An silk lanterns for a shop in Hanoi', 'Đèn lồng lụa Hội An cho cửa hàng ở Hà Nội'), cat: 'furniture-appliances', catName: tr('Home', 'Nhà cửa') },
    { key: 'teach', tile: 'pz-teach', q: tr('English teaching jobs in Ho Chi Minh City', 'Việc làm dạy tiếng Anh ở TP.HCM'), cat: 'jobs', catName: tr('Jobs', 'Việc làm') },
    { key: 'home', tile: 'pz-home', q: tr('Moving sale: furniture leaving Saigon this month', 'Thanh lý đồ chuyển nhà ở Sài Gòn tháng này'), cat: 'moving-sale', catName: tr('Moving sales', 'Thanh lý chuyển nhà') },
    { key: 'van', tile: 'pz-van', q: tr('A van and driver to move house in District 7', 'Thuê xe tải và tài xế chuyển nhà ở Quận 7'), cat: 'services', catName: tr('Services', 'Dịch vụ') },
  ]
}
