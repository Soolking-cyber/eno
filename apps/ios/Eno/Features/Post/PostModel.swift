import Foundation
import Observation
import SwiftUI
import PhotosUI
import AVFoundation
import CoreLocation

// Post-a-listing state over the existing APIs: photos upload immediately on
// selection (multipart /api/upload — server watermarks + fingerprints), then
// one JSON POST /api/listings. Server contract: categorySlug + title(≥3) +
// contactPhone(≥9 digits) + price required; ≥3 DISTINCT-ANGLE photos enforced
// server-side via dHash (photos_min); phone numbers in any text field are
// rejected (contact_in_text). Guest posting is allowed — identity rides the
// contact phone; the Bearer attaches automatically when signed in.
//
// Web-parity pass (2026-07-20): condition is STRICTLY new|used (the taxonomy's
// only condition values — anything else never matches the web's facet filters),
// chip facets + range facets from /api/categories meta (required to fill, like
// the web wizard), brand/model on brandable categories, listing type (intent),
// urgent⇄negotiable coupling, contactName, description ≥20 like the web, and
// publish errors mapped by the server's error CODE, not just the status.
@MainActor
@Observable
final class PostModel {
    struct Photo: Identifiable {
        let id = UUID()
        var image: UIImage
        var url: String?      // nil while uploading
        var failed = false
    }

    var photos: [Photo] = []
    // Optional single clip (≤60s). Uploaded on pick via sign→PUT→complete; the
    // native export is already H.264 mp4 so the server's transcode step is skipped.
    var videoURL: String?
    var videoUploading = false
    var videoError: String?
    var category: AppCategory?
    var catMeta: CategoriesResponse.Cat?
    var subcategory: CategoriesResponse.Sub?
    var subs: [CategoriesResponse.Sub] = []
    var listingType: String?
    var brand = ""
    var model = ""
    var title = ""
    var descriptionText = ""
    var priceText = ""
    var negotiable = false // a fixed price until the seller opens it to offers (the web wizard's default)
    var urgent = false
    var condition: String? // 'new' | 'used' — the taxonomy's ONLY condition values
    var attributes: [String: String] = [:]  // chip-facet key → option value
    var rangeTexts: [String: String] = [:]  // range column → raw numeric text
    /// A hiring post's "Apply by" day, YYYY-MM-DD in Vietnam (ApplyBy.swift) — nil until the seller picks one: no prefill.
    /// Kept OUT of `attributes` so a subcategory change (which prunes those to the shelf's facets) keeps it, as the web
    /// keeps it across Jobs shelves; it joins the attributes payload only on a hiring post (submit).
    var applyBy: String?
    var contactName = ""
    var contactPhone = ""
    var provinces: [GeoUnit] = []
    var wards: [GeoUnit] = []
    var province: GeoUnit?
    var ward: GeoUnit?
    var submitting = false
    var errorMessage: String?
    var createdId: String?
    var autofilling = false
    var autofillError: String?
    // "Use my current location" (web parity: post-wizard useMyLocation).
    var locating = false
    var locationError: String?
    @ObservationIgnored private let locator = LocationProvider()
    // Bumped on every location action (manual pick OR geolocate). An in-flight
    // geolocation checks it after each await and bails if a newer action superseded
    // it — so a late reverse-geocode can't clobber a manual pick, or pair a province
    // with another province's wards (codex review, 2026-07-20).
    @ObservationIgnored private var geoGen = 0

    // Fallback condition labels when the taxonomy meta hasn't loaded (stale CDN):
    // same vocabulary as taxonomy.ts COND — never invent values beyond new|used.
    static let conditionFallback: [(value: String, en: String, vi: String)] = [
        ("new", "New / Like new", "Mới / Như mới"), ("used", "Used", "Đã dùng"),
    ]

    // ── facet plumbing ──
    var conditionFacet: CategoriesResponse.Facet? {
        catMeta?.facets?.first { $0.key == "condition" && $0.applies(toSubcategory: subcategory?.slug) }
    }
    /// Chip facets applicable right now (subcats-restricted ones need the matching sub).
    var chipFacets: [CategoriesResponse.Facet] {
        (catMeta?.facets ?? []).filter {
            $0.kind != "range" && $0.key != "condition" && $0.applies(toSubcategory: subcategory?.slug)
        }
    }
    var rangeFacets: [CategoriesResponse.Facet] {
        (catMeta?.facets ?? []).filter { $0.kind == "range" && $0.applies(toSubcategory: subcategory?.slug) }
    }
    var types: [CategoriesResponse.TypeOption] { catMeta?.types ?? [] }
    /// The form asks a hiring post its "Apply by" day — on the intent the server will store: an unset one is the
    /// category's first type (taxonomy.ts resolveListingType), which in Jobs is `job`, also while the taxonomy loads.
    var applyByAsked: Bool {
        ApplyBy.isHiringPost(categorySlug: category?.slug, listingType: listingType ?? types.first?.value ?? "job")
    }
    /// What keeps the day from posting, or nil — required on a hiring post, from tomorrow to 180 days ahead.
    var applyByProblem: ApplyBy.Problem? { applyByAsked ? ApplyBy.problem(applyBy) : nil }
    var brandable: Bool { catMeta?.brandable ?? false }

    var uploadedUrls: [String] { photos.compactMap(\.url) }
    var canSubmit: Bool {
        uploadedUrls.count >= minPhotos && category != nil &&
        title.trimmingCharacters(in: .whitespaces).count >= 3 &&
        // Web parity: the description is required, ≥20 chars — thin listings
        // never leave the web wizard either.
        descriptionText.trimmingCharacters(in: .whitespacesAndNewlines).count >= 20 &&
        (conditionFacet == nil || condition != nil) &&
        chipFacets.allSatisfy { !(attributes[$0.key] ?? "").isEmpty } &&
        applyByProblem == nil &&
        Int(priceText.filter(\.isNumber)) != nil &&
        contactPhone.filter(\.isNumber).count >= 9 && !submitting && !videoUploading
    }

    // The required-field checks broken out per FORM SECTION in visual (top-to-bottom)
    // order, so the view can red-highlight each unmet one and scroll to the first on
    // a failed Post tap (web post-wizard scrollToMissing parity). Kept in lockstep
    // with canSubmit above.
    enum FormField: Hashable { case photos, category, details, specifics, price, contact }
    var missingFields: [FormField] {
        var m: [FormField] = []
        if uploadedUrls.count < minPhotos { m.append(.photos) }
        if category == nil { m.append(.category) }
        if title.trimmingCharacters(in: .whitespaces).count < 3 ||
           descriptionText.trimmingCharacters(in: .whitespacesAndNewlines).count < 20 { m.append(.details) }
        if (conditionFacet != nil && condition == nil) ||
           !chipFacets.allSatisfy({ !(attributes[$0.key] ?? "").isEmpty }) ||
           applyByProblem != nil { m.append(.specifics) }
        if Int(priceText.filter(\.isNumber)) == nil { m.append(.price) }
        if contactPhone.filter(\.isNumber).count < 9 { m.append(.contact) }
        return m
    }

    func start() async {
        if AuthModel.shared.isSignedIn, contactPhone.isEmpty || contactName.isEmpty,
           let me: MeResponse = try? await APIClient.shared.get("api/me"),
           let user = me.user {
            if contactPhone.isEmpty, let phone = user.phone { contactPhone = phone }
            if contactName.isEmpty {
                // Business accounts post under the shop name, like the web wizard.
                contactName = (user.accountType == "business" ? user.businessName : nil) ?? user.displayName ?? ""
            }
        }
        if provinces.isEmpty,
           let r: ProvincesResponse = try? await APIClient.shared.get("api/geo", query: [URLQueryItem(name: "type", value: "provinces")]) {
            provinces = r.provinces
        }
    }

    // ✨ AI auto-fill from the cover photo. ON-DEVICE FIRST (owner directive):
    // Apple Vision + the on-device Foundation model do it free, private, offline
    // and with NO login on capable devices (iPhone 15 Pro+/Apple Intelligence).
    // Only when the device can't (older hardware) does it fall back to the paid,
    // login-gated server /api/ai/classify. Title is filled only when still empty.
    func autofill() async {
        guard let image = photos.first?.image,
              let jpeg = image.jpegData(compressionQuality: 0.85) else {
            autofillError = L10n.tr("Add a photo first.", "Thêm ảnh trước đã.")
            return
        }
        autofilling = true
        autofillError = nil
        defer { autofilling = false }

        // Owner directive (2026-07-20): the on-device model (Apple Vision) is too
        // weak — ALWAYS use the server Gemini 3.5-flash classifier. It's login-
        // gated (burns paid credit), but posting is already auth-gated. The
        // OnDeviceAI path is kept in the tree but no longer called.
        guard AuthModel.shared.isSignedIn else {
            autofillError = L10n.tr("Sign in to auto-fill with AI.", "Đăng nhập để điền tự động bằng AI.")
            return
        }
        do {
            let r = try await APIClient.shared.classify(jpeg: jpeg, lang: L10n.isVi ? "vi" : "en")
            if r.unclear == true {
                autofillError = L10n.tr("Couldn't read the item — try a close photo of just the product.",
                                        "Chưa nhận ra món đồ — thử chụp gần chỉ riêng sản phẩm.")
                return
            }
            await apply(r)
        } catch APIError.http(401) {
            autofillError = L10n.tr("Sign in to auto-fill with AI.", "Đăng nhập để điền tự động bằng AI.")
        } catch APIError.http(429) {
            autofillError = L10n.tr("Too many AI requests — try again later.", "Quá nhiều yêu cầu AI — thử lại sau.")
        } catch {
            autofillError = L10n.tr("Couldn't read the photo. Fill in the details below.",
                                    "Không đọc được ảnh. Điền thông tin bên dưới.")
        }
    }

    // Populate the form from a classify result (shared by both on-device + server).
    private func apply(_ r: ClassifyResult) async {
        if let slug = r.categorySlug, let cat = Categories.bySlug(slug) {
            // The seller's "Apply by" day stays through a fill that keeps the post in Jobs — no photo says when
            // applications close — and goes with a move out of it (web post-wizard keptApplyBy).
            if cat.slug != "jobs" { applyBy = nil }
            category = cat
            let meta = await Taxonomy.shared.category(for: slug)
            catMeta = meta
            subs = meta?.subcategories ?? []
            listingType = r.listingType ?? meta?.types?.first?.value
            if let subSlug = r.subcategorySlug { subcategory = subs.first { $0.slug == subSlug } }
        }
        if let c = r.condition, c == "new" || c == "used" { condition = c }
        if brandable, r.brandUncertain != true, let b = r.brand, !b.isEmpty {
            brand = b
            if let m = r.model { model = m }
        }
        if let attrs = r.attributes {
            for (k, v) in attrs where chipFacets.contains(where: { $0.key == k }) { attributes[k] = v }
        }
        // Web parity: never overwrite a title the seller already typed.
        if title.trimmingCharacters(in: .whitespaces).isEmpty, let t = r.title, !t.isEmpty {
            title = String(t.prefix(140))
        }
    }

    func pickCategory(_ cat: AppCategory) {
        category = cat
        subcategory = nil
        catMeta = nil
        condition = nil
        attributes = [:]
        rangeTexts = [:]
        brand = ""
        model = ""
        listingType = nil
        applyBy = nil
        Task {
            let meta = await Taxonomy.shared.category(for: cat.slug)
            // Ignore a stale load if the user already switched category again.
            guard category?.slug == cat.slug else { return }
            catMeta = meta
            subs = meta?.subcategories ?? []
            listingType = meta?.types?.first?.value
        }
    }

    func pickSubcategory(_ sub: CategoriesResponse.Sub?) {
        subcategory = sub
        // A subcats-restricted facet that no longer applies must not linger in
        // the payload (e.g. motorbike cc after switching to a car subcategory).
        let validKeys = Set(chipFacets.map(\.key))
        attributes = attributes.filter { validKeys.contains($0.key) }
        let validRanges = Set(rangeFacets.compactMap(\.range?.column))
        rangeTexts = rangeTexts.filter { validRanges.contains($0.key) }
        if conditionFacet == nil { condition = nil }
    }

    // Urgent forces open-to-offers; fixed price clears urgent (web coupling,
    // mirrored server-side — a fixed-price urgent post would 409 offers anyway).
    func setUrgent(_ on: Bool) {
        urgent = on
        if on { negotiable = true }
    }
    func setNegotiable(_ on: Bool) {
        negotiable = on
        if !on { urgent = false }
    }

    func pickProvince(_ p: GeoUnit) {
        geoGen &+= 1                 // a manual pick cancels any in-flight geolocation fill
        let gen = geoGen
        province = p
        ward = nil
        wards = []
        Task {
            if let r: WardsResponse = try? await APIClient.shared.get("api/geo", query: [
                URLQueryItem(name: "type", value: "wards"),
                URLQueryItem(name: "province", value: p.code),
            ]) {
                guard geoGen == gen else { return }   // superseded by a newer action
                wards = r.wards
            }
        }
    }

    // Manual ward pick — also invalidates any in-flight geolocation fill so a late
    // reverse-geocode can't overwrite the user's explicit choice.
    func pickWard(_ code: String) {
        geoGen &+= 1
        ward = wards.first { $0.code == code }
    }

    // One-tap "Use my current location" (web parity: post-wizard useMyLocation):
    // geolocate → reverse-geocode → resolve the province/ward NAMES to real /api/geo
    // codes and fill the pickers. Any failure leaves the manual pickers untouched.
    func useMyLocation() async {
        guard !locating else { return }
        locating = true
        locationError = nil
        geoGen &+= 1                 // claim the location state; a manual pick will supersede
        let gen = geoGen
        defer { locating = false }
        let coord: CLLocationCoordinate2D
        do {
            coord = try await locator.current()
        } catch LocationProvider.LocationError.denied {
            locationError = L10n.tr("Allow location access in Settings to use this.", "Cho phép truy cập vị trí trong Cài đặt để dùng.")
            return
        } catch {
            locationError = L10n.tr("Could not get your location. Try again.", "Không lấy được vị trí. Thử lại nhé.")
            return
        }
        // User manually changed the area while we were locating → abandon (don't clobber).
        guard geoGen == gen else { return }
        // Provinces must be loaded to resolve the name → code (start() usually has them).
        if provinces.isEmpty {
            if let r: ProvincesResponse = try? await APIClient.shared.get("api/geo", query: [URLQueryItem(name: "type", value: "provinces")]) {
                provinces = r.provinces
            }
        }
        guard let geo: ReverseGeocode = try? await APIClient.shared.get("api/reverse-geocode", query: [
            URLQueryItem(name: "lat", value: String(coord.latitude)),
            URLQueryItem(name: "lng", value: String(coord.longitude)),
            URLQueryItem(name: "lang", value: L10n.isVi ? "vi" : "en"),
        ]), !geo.province.isEmpty, let p = Self.findUnit(provinces, geo.province) else {
            guard geoGen == gen else { return }   // don't overwrite a manual pick's error state
            locationError = L10n.tr("Couldn't match your area — pick it below.", "Không khớp khu vực — hãy chọn bên dưới.")
            return
        }
        // Bail if superseded before we commit the province (a manual pick raced in).
        guard geoGen == gen else { return }
        // Select the province, load its wards, then match the ward from the geocoder's
        // candidate names (the precise top result often omits the official ward).
        province = p
        ward = nil
        wards = []
        if let r: WardsResponse = try? await APIClient.shared.get("api/geo", query: [
            URLQueryItem(name: "type", value: "wards"),
            URLQueryItem(name: "province", value: p.code),
        ]) {
            guard geoGen == gen else { return }   // a manual pick superseded us mid-wards-load
            wards = r.wards
            let candidates = geo.wardCandidates.isEmpty ? (geo.ward.isEmpty ? [] : [geo.ward]) : geo.wardCandidates
            for cand in candidates {
                if let w = Self.findUnit(wards, cand) { ward = w; break }
            }
        }
    }

    // Normalize a VN admin name for matching (mirrors area-filter norm): fold
    // diacritics, đ→d, drop the administrative prefix, keep alphanumerics.
    static func norm(_ s: String) -> String {
        var t = s.folding(options: .diacriticInsensitive, locale: Locale(identifier: "en")).lowercased()
        t = t.replacingOccurrences(of: "đ", with: "d")
        t = t.replacingOccurrences(of: #"\b(tinh|thanh pho|tp|quan|huyen|phuong|xa|thi tran|thi xa)\b\.?"#, with: "", options: .regularExpression)
        t = t.replacingOccurrences(of: #"[^a-z0-9]+"#, with: " ", options: .regularExpression)
        return t.trimmingCharacters(in: .whitespaces)
    }
    // Resolve a geocoder name to one of our GeoUnits (exact-normalized first, then a
    // containment match). Native GeoUnit carries only the VI name.
    static func findUnit(_ list: [GeoUnit], _ raw: String) -> GeoUnit? {
        let n = norm(raw)
        guard !n.isEmpty else { return nil }
        if let exact = list.first(where: { norm($0.name) == n }) { return exact }
        return list.first(where: { let un = norm($0.name); return un.contains(n) || n.contains(un) })
    }

    // ── photos ──
    func add(items: [PhotosPickerItem]) async {
        for item in items {
            guard photos.count < 6 else { break }
            guard let data = try? await item.loadTransferable(type: Data.self),
                  let ui = UIImage(data: data) else { continue }
            let normalized = Self.normalize(ui)
            let photo = Photo(image: normalized)
            photos.append(photo)
            await upload(photo.id)
        }
    }

    // A freshly captured camera photo — same normalize + upload path as the
    // library picker.
    func addCameraImage(_ image: UIImage) async {
        guard photos.count < 6 else { return }
        let photo = Photo(image: Self.normalize(image))
        photos.append(photo)
        await upload(photo.id)
    }

    func retryUpload(_ id: UUID) async {
        guard let idx = photos.firstIndex(where: { $0.id == id }) else { return }
        photos[idx].failed = false
        await upload(id)
    }

    // ── video (single optional clip, ≤60s) ──
    private struct VideoSign: Decodable { let path: String; let token: String; let signedUrl: String }
    private struct VideoDone: Decodable { let url: String }

    // Pick/capture → duration-gate → export to a compact H.264 mp4 → sign → PUT
    // to the signed Supabase URL → complete (server verifies magic bytes, returns
    // the canonical URL). The export both compresses (iPhone HEVC clips blow past
    // the 50MB ceiling raw) and normalizes to mp4, so no server transcode is needed.
    func addVideo(from sourceURL: URL) async {
        videoUploading = true
        videoError = nil
        defer { videoUploading = false }
        do {
            let asset = AVURLAsset(url: sourceURL)
            let seconds = try await CMTimeGetSeconds(asset.load(.duration))
            guard seconds.isFinite else {
                videoError = L10n.tr("Couldn't read this video — try another.", "Không đọc được video này — thử video khác."); return
            }
            guard seconds <= 61 else {
                videoError = L10n.tr("Video must be 60 seconds or less.", "Video phải dài tối đa 60 giây."); return
            }
            let mp4 = try await Self.exportMP4(asset)
            defer { try? FileManager.default.removeItem(at: mp4) }
            // Check the exported size from the file attribute BEFORE reading any
            // bytes, and STREAM the upload from the file — never load the whole
            // clip into memory (a Data(contentsOf:) on a large clip trips Jetsam).
            let size = ((try? FileManager.default.attributesOfItem(atPath: mp4.path))?[.size] as? Int) ?? 0
            guard size > 0 else {
                videoError = L10n.tr("Couldn't read this video — try another.", "Không đọc được video này — thử video khác."); return
            }
            guard size <= 50 * 1024 * 1024 else {
                videoError = L10n.tr("Video is too large — try a shorter clip.", "Video quá lớn — thử clip ngắn hơn."); return
            }
            let sign: VideoSign = try await APIClient.shared.post("api/upload/video/sign", body: ["type": "video/mp4", "size": size])
            guard let signedURL = URL(string: sign.signedUrl) else {
                videoError = L10n.tr("Upload failed. Try again.", "Tải lên thất bại. Thử lại."); return
            }
            var put = URLRequest(url: signedURL)
            put.httpMethod = "PUT"
            put.setValue("video/mp4", forHTTPHeaderField: "Content-Type")
            put.setValue("false", forHTTPHeaderField: "x-upsert")
            put.setValue("max-age=31536000", forHTTPHeaderField: "cache-control")
            let (_, resp) = try await URLSession.shared.upload(for: put, fromFile: mp4)
            guard let http = resp as? HTTPURLResponse, (200..<300).contains(http.statusCode) else {
                videoError = L10n.tr("Upload failed. Try again.", "Tải lên thất bại. Thử lại."); return
            }
            let done: VideoDone = try await APIClient.shared.post("api/upload/video/complete", body: ["path": sign.path])
            videoURL = done.url
        } catch {
            videoError = L10n.tr("Couldn't add the video. Try again.", "Không thêm được video. Thử lại.")
        }
    }

    func removeVideo() {
        videoURL = nil
        videoError = nil
    }

    // Compress + normalize to an mp4 that fits the 50MB ceiling and plays in the
    // browser (H.264). 720p is plenty for a marketplace clip.
    private static func exportMP4(_ asset: AVAsset) async throws -> URL {
        let out = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString + ".mp4")
        guard let session = AVAssetExportSession(asset: asset, presetName: AVAssetExportPreset1280x720) else {
            throw NSError(domain: "video", code: 1)
        }
        session.outputURL = out
        session.outputFileType = .mp4
        session.shouldOptimizeForNetworkUse = true
        // Strip GPS/identifying metadata — the clip is publicly downloadable, so a
        // video recorded at home must not ship its ISO-6709 coordinates.
        session.metadataItemFilter = .forSharing()
        await withCheckedContinuation { (cont: CheckedContinuation<Void, Never>) in
            session.exportAsynchronously { cont.resume() }
        }
        guard session.status == .completed else {
            throw session.error ?? NSError(domain: "video", code: 2)
        }
        return out
    }

    func remove(_ id: UUID) {
        photos.removeAll { $0.id == id }
    }

    private func upload(_ id: UUID) async {
        guard let idx = photos.firstIndex(where: { $0.id == id }),
              let jpeg = photos[idx].image.jpegData(compressionQuality: 0.85) else { return }
        do {
            let urls = try await APIClient.shared.uploadImages([jpeg])
            if let i = photos.firstIndex(where: { $0.id == id }) {
                if let url = urls.first { photos[i].url = url } else { photos[i].failed = true }
            }
        } catch {
            if let i = photos.firstIndex(where: { $0.id == id }) { photos[i].failed = true }
        }
    }

    /// Downscale + JPEG-normalize (HEIC in, JPEG out; server re-scales to 1600).
    private static func normalize(_ image: UIImage, maxEdge: CGFloat = 2000) -> UIImage {
        let size = image.size
        let scale = min(1, maxEdge / max(size.width, size.height))
        guard scale < 1 else { return image }
        let target = CGSize(width: size.width * scale, height: size.height * scale)
        return UIGraphicsImageRenderer(size: target).image { _ in
            image.draw(in: CGRect(origin: .zero, size: target))
        }
    }

    // ── submit ──
    private struct CreateResponse: Codable {
        let id: String
    }
    private struct APIErrorBody: Codable {
        let error: String?
        let detail: String?
    }

    /// Minimum DISTINCT photos to publish in this category — the Swift mirror of `minPhotosFor`
    /// (src/lib/publish-guard.ts:21).
    ///
    /// ⛔ NEVER RE-HARDCODE 3, WHICH IS EXACTLY WHAT THIS APP DID in three places. The 3-angle rule
    /// exists so a buyer can inspect a physical item before paying; a visa service, a language lesson
    /// or a cleaner has no object with three sides, so the only way to satisfy it is padding — the same
    /// shot three times, or unrelated stock photos, both strictly worse than one honest picture. The web
    /// carved `services` out for that reason (owner, 2026-07-21) and iOS kept refusing those sellers.
    var minPhotos: Int { category?.slug == "services" ? 1 : 3 }

    func submit() async {
        guard canSubmit, let category else { return }
        submitting = true
        defer { submitting = false }
        errorMessage = nil
        var body: [String: Any] = [
            "categorySlug": category.slug,
            "title": title.trimmingCharacters(in: .whitespaces),
            "description": descriptionText.trimmingCharacters(in: .whitespacesAndNewlines),
            "price": Int(priceText.filter(\.isNumber)) ?? 0,
            "contactPhone": contactPhone,
            "negotiable": negotiable,
            "urgent": urgent,
            "images": uploadedUrls,
        ]
        if let videoURL { body["video"] = videoURL }
        let name = contactName.trimmingCharacters(in: .whitespaces)
        if !name.isEmpty { body["contactName"] = name }
        if let subcategory { body["subcategorySlug"] = subcategory.slug }
        if let listingType { body["listingType"] = listingType }
        if let condition { body["condition"] = condition }
        var filledAttributes = attributes.filter { !$0.value.isEmpty }
        // ⛔ The "Apply by" day travels with a HIRING post only (web post-wizard-payload.ts attributesPayload `hiring`):
        // flipped to "Looking for work", the form stops asking it, and a day the seller can no longer see is not sent.
        if applyByAsked, let applyBy { filledAttributes[ApplyBy.key] = applyBy }
        if !filledAttributes.isEmpty { body["attributes"] = filledAttributes }
        for facet in rangeFacets {
            guard let range = facet.range, let raw = rangeTexts[range.column], !raw.isEmpty else { continue }
            // engineL is the one 1-decimal column; everything else is integral.
            // Clamp client-side to the declared bounds (server re-clamps).
            if range.column == "engineL", let v = Double(raw.replacingOccurrences(of: ",", with: ".")) {
                body[range.column] = min(max(v, range.min), range.max)
            } else if let v = Int(raw.filter(\.isNumber)) {
                body[range.column] = min(max(Double(v), range.min), range.max)
            }
        }
        if brandable {
            let b = brand.trimmingCharacters(in: .whitespaces)
            let m = model.trimmingCharacters(in: .whitespaces)
            if !b.isEmpty { body["brand"] = b }
            if !b.isEmpty && !m.isEmpty { body["model"] = m }
        }
        // The wizard's location contract: ward name flattens into district.
        if let province {
            body["city"] = province.name
            body["district"] = ward?.name ?? province.name
            body["location"] = ward?.name ?? province.name
        }
        do {
            let (data, status) = try await Self.postListing(body)
            if (200..<300).contains(status), let r = try? JSONDecoder().decode(CreateResponse.self, from: data) {
                createdId = r.id
                reset()
            } else {
                let code = (try? JSONDecoder().decode(APIErrorBody.self, from: data))?.error
                errorMessage = Self.explain(code: code, status: status, minPhotos: minPhotos)
            }
        } catch {
            errorMessage = L10n.tr("Could not post. Check your connection and try again.",
                                   "Không đăng được. Kiểm tra kết nối rồi thử lại.")
        }
    }

    // Raw call (not APIClient.post) because the publish-guard's error CODES —
    // contact_in_text, banned_words, photos_min… — live in the error BODY, and
    // per-code copy is the difference between "fix the phone number in your
    // text" and a shrug. Same Bearer + UA conventions as APIClient.
    private static func postListing(_ body: [String: Any]) async throws -> (Data, Int) {
        var req = URLRequest(url: URL(string: "https://eno.vn/api/listings")!)
        req.httpMethod = "POST"
        req.setValue("application/json", forHTTPHeaderField: "Content-Type")
        req.setValue("EnoNativeApp/1 ios-native", forHTTPHeaderField: "User-Agent")
        if let token = APIClient.shared.accessToken {
            req.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        }
        req.httpBody = try JSONSerialization.data(withJSONObject: body)
        let (data, response) = try await URLSession.shared.data(for: req)
        return (data, (response as? HTTPURLResponse)?.statusCode ?? 0)
    }

    private func reset() {
        photos = []
        title = ""
        descriptionText = ""
        priceText = ""
        negotiable = false
        urgent = false
        condition = nil
        subcategory = nil
        attributes = [:]
        rangeTexts = [:]
        brand = ""
        model = ""
        applyBy = nil
        videoURL = nil
        videoError = nil
    }

    /// ⚠️ `minPhotos` is PASSED IN rather than read off the instance: this is a static mapper by
    /// design (it is pure, and the tests drive it without a model), so the category-dependent number
    /// has to travel with the call.
    private static func explain(code: String?, status: Int, minPhotos: Int) -> String {
        switch code {
        case "contact_in_text":
            return L10n.tr("Remove phone numbers, emails, links or addresses from the title and description — buyers contact you in-app.",
                           "Vui lòng bỏ số điện thoại, email, liên kết hay địa chỉ khỏi tiêu đề và mô tả — người mua liên hệ trong ứng dụng.")
        case "banned_words":
            return L10n.tr("The listing mentions an item that can't be sold on eno.",
                           "Tin đăng nhắc đến mặt hàng không được phép bán trên eno.")
        case "photos_min", "photo_required":
            // ⚠️ The number follows the category — see `minPhotos`. Saying "3" to a services seller who
            // needs 1 sends them looking for photos that were never required.
            return minPhotos == 1
                ? L10n.tr("Add at least one clear photo.", "Cần ít nhất một ảnh rõ nét.")
                : L10n.tr("Add at least 3 photos taken from different angles.",
                          "Cần ít nhất 3 ảnh chụp từ các góc khác nhau.")
        // ⛔ THE IDENTITY GATE'S FOUR STATES, WHICH ALL RENDERED AS "Try again". They are legal blocks
        // (NĐ 248/2026), not quality ones, and publish-guard.ts throws a DISTINCT code for each
        // precisely because "we couldn't read your photo" and "your account is suspended" must never
        // reach the same person with the same words.
        case "identity_unverified":
            return L10n.tr("Verify your identity before posting — it takes a few minutes.",
                           "Hãy xác minh danh tính trước khi đăng tin — chỉ mất vài phút.")
        case "identity_pending":
            return L10n.tr("Your identity check is still being reviewed. We'll email you the result, usually within a working day.",
                           "Hồ sơ xác minh của bạn đang được xét duyệt. Chúng tôi sẽ gửi email kết quả, thường trong một ngày làm việc.")
        case "identity_expired":
            return L10n.tr("Your verified document has expired — verify again with a current one to keep posting.",
                           "Giấy tờ đã xác minh của bạn đã hết hạn — hãy xác minh lại bằng giấy tờ còn hiệu lực để tiếp tục đăng tin.")
        case "identity_suspended":
            return L10n.tr("This account cannot post right now. Please contact support.",
                           "Tài khoản này hiện không thể đăng tin. Vui lòng liên hệ hỗ trợ.")
        case "location_required":
            return L10n.tr("Choose where the item is — buyers filter by area.",
                           "Hãy chọn khu vực của món đồ — người mua lọc theo khu vực.")
        case "contact_in_name":
            // ⚠️ FIXED IN SETTINGS, NOT IN THE LISTING — the web separates this from contact_in_text
            // for exactly that reason, after a seller whose display name was their email got told to
            // clean a listing that was already clean.
            return L10n.tr("Your account display name contains contact details — change it in Settings, then post.",
                           "Tên hiển thị của tài khoản có chứa thông tin liên hệ — hãy đổi trong Cài đặt rồi đăng lại.")
        case "account_restricted":
            return L10n.tr("Your account is restricted from posting while its trust score recovers.",
                           "Tài khoản của bạn đang bị hạn chế đăng tin trong khi điểm tin cậy hồi phục.")
        case "duplicate_listing":
            return L10n.tr("This looks like a duplicate of one of your active listings.",
                           "Tin này trùng với một tin đang đăng của bạn.")
        case "phone_taken":
            return L10n.tr("This phone number belongs to another account — sign in with it to post.",
                           "Số điện thoại này thuộc tài khoản khác — hãy đăng nhập bằng số đó để đăng tin.")
        case "account_restricted", "account_held", "account_suspended":
            return L10n.tr("Your account can't post right now.", "Tài khoản của bạn hiện chưa thể đăng tin.")
        case "probation_listing_cap":
            return L10n.tr("New accounts can only run a few listings at once — try again after one sells or expires.",
                           "Tài khoản mới chỉ đăng được vài tin cùng lúc — thử lại khi một tin đã bán hoặc hết hạn.")
        case "rate_limited":
            return L10n.tr("Too many listings for now — try again later.", "Bạn đăng hơi nhiều — thử lại sau nhé.")
        case "unknown_category":
            return L10n.tr("Pick a category and try again.", "Chọn danh mục rồi thử lại.")
        // A hiring post's "Apply by" day (apply-by.ts): the form checks the same window first, so these come only from a form
        // left open across midnight in Vietnam — or a server that has started requiring the day of this app too.
        case "apply_by_required", "apply_by_invalid":
            return ApplyBy.errorText
        case "invalid_input":
            return L10n.tr("Check the title, price and phone number, then try again.",
                           "Kiểm tra tiêu đề, giá và số điện thoại rồi thử lại.")
        default:
            switch status {
            case 429: return L10n.tr("Too many listings for now — try again later.", "Bạn đăng hơi nhiều — thử lại sau nhé.")
            case 403: return L10n.tr("Your account can't post right now.", "Tài khoản của bạn hiện chưa thể đăng tin.")
            default: return L10n.tr("Could not post. Try again.", "Không đăng được. Thử lại.")
            }
        }
    }
}

struct GeoUnit: Codable, Identifiable, Hashable {
    let code: String
    let name: String
    var id: String { code }
}

// GET /api/reverse-geocode?lat=&lng=&lang= → { address, district, province, ward,
// wardCandidates } (Google/Nominatim display names, resolved to /api/geo codes).
struct ReverseGeocode: Codable {
    let province: String
    let ward: String
    let wardCandidates: [String]
    // address/district also returned but unused by the wizard fill.
    enum CodingKeys: String, CodingKey { case province, ward, wardCandidates }
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        province = (try? c.decode(String.self, forKey: .province)) ?? ""
        ward = (try? c.decode(String.self, forKey: .ward)) ?? ""
        wardCandidates = (try? c.decode([String].self, forKey: .wardCandidates)) ?? []
    }
}

struct ProvincesResponse: Codable {
    let provinces: [GeoUnit]
}

struct WardsResponse: Codable {
    let wards: [GeoUnit]
}
