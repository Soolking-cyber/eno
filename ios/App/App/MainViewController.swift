import UIKit
import WebKit
import Capacitor
import GoogleMobileAds

/// Self-healing WebView shell for the REMOTE-SERVER build (the app loads https://eno.vn live).
///
/// Capacitor's default navigation handler does NOTHING useful on a failed provisional load unless an
/// `errorPathURL` is configured — so a dropped/aborted first request leaves a BLANK screen. The iOS
/// Simulator's virtualized HTTP/3 stack reproduces this on essentially every relaunch with
/// `NSURLErrorDomain -1005` (real devices hit the same on a transient network blip). This subclass
/// watches the WebView after each foregrounding and, if it committed no page, reloads it from the
/// server URL with a short backoff — so the app recovers itself instead of showing black.
class MainViewController: CAPBridgeViewController {
    private var reloadAttempts = 0
    private var watchdogGeneration = 0
    private let refreshControl = UIRefreshControl()
    /// Bumped on every pull so a stale safety-ceiling timer (or a late done-message from a previous
    /// pull) can't retract a NEWER pull's spinner. See handlePullRefresh / endRefresh.
    private var refreshGeneration = 0
    private var foregroundObserver: NSObjectProtocol?
    /// Where the user actually was, so a blank-page recovery can put them back (see `reloadFromServer`).
    private var lastGoodURL: URL?
    private var urlObservation: NSKeyValueObservation?
    /// The origin worth returning to = the host of `server.url` in capacitor.config.ts, https://eno.vn
    /// (owner, 2026-10-06: the app renders eno.vn only). ⛔ NEVER a forum host: Capacitor hands
    /// eno.forum to Safari, so a recovery reload aimed at one would eject the user from the app — and
    /// no forum page may render in it anyway. www.eno.vn is left out on purpose: it 308s to the apex
    /// for every path, so it is never a page worth returning to, and leaving it out means a recovery
    /// reload never depends on the www being in `allowNavigation`.
    private static let firstPartyHosts: Set<String> = ["eno.vn"]

    /// Forwards every WKNavigationDelegate message to Capacitor's own handler EXCEPT the two
    /// failure callbacks, which it filters first. See `BenignNavigationError` below for why.
    private var navigationFilter: NavigationFailureFilter?

    /// The adults-only gate (AgeGate.swift, 1.1). It starts open — the first page is not held for Apple's region signal
    /// (2–3 s measured; see AgeGate) — and closes while Apple is asked where the law applies (`.pending`) or after an
    /// answer that does not prove 18+. While closed, NavigationFailureFilter cancels every main-frame eno.vn load — the
    /// watchdog's reloads, AppDelegate's deep links, a link tap, a pull-to-refresh — and remembers the last in `heldURL`.
    /// Below iOS 26.2 it never closes.
    private let ageGate = AgeGate()
    private var heldURL: URL?
    private var ageBlockController: AgeGateBlockViewController?
    /// 1.2's native chrome over the web (EnoShell.swift): tab bar, page slides, long-press previews, the launch picture.
    private var shell: EnoShell?
    /// Opaque, over the page, while Apple is asked where the law applies (`.pending`): the site may already be up (the
    /// first page is not held), but it cannot be used until the answer. Apple's sheet presents above it.
    private lazy var ageCover: UIView = {
        let cover = UIView()
        cover.backgroundColor = .systemBackground
        cover.accessibilityViewIsModal = true // VoiceOver cannot reach the page behind it
        cover.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        let spinner = UIActivityIndicatorView(style: .medium)
        spinner.translatesAutoresizingMaskIntoConstraints = false
        spinner.startAnimating()
        cover.addSubview(spinner)
        NSLayoutConstraint.activate([
            spinner.centerXAnchor.constraint(equalTo: cover.centerXAnchor),
            spinner.centerYAnchor.constraint(equalTo: cover.centerYAnchor),
        ])
        return cover
    }()

    /// Registers the shell's own plugin, `EnoSignIn` (EnoSignInPlugin.swift: Sign in with Apple, and Google through
    /// ASWebAuthenticationSession — build 3 of 1.0.3 on). Capacitor auto-registers only the npm plugins listed in the
    /// generated capacitor.config.json, so an in-repo plugin is registered by hand; the bridge keeps the instance.
    ///
    /// ⚠️ HERE, NOT IN viewDidLoad. CAPBridgeViewController calls this from loadView, right after the bridge exists
    /// and BEFORE the WebView loads its first page (loadWebView runs in viewDidLoad). registerPluginInstance adds the
    /// plugin's JS as a document-start user script, so the very first document already answers
    /// `Capacitor.isPluginAvailable('EnoSignIn')` — what the pre-paint head script (src/app/[lang]/layout.tsx) reads
    /// to set `native-siwa`, the class that lets the sign-in buttons show on the first frame. Registered any later,
    /// the first page would render as build 2 (no Apple, no Google) until the next full navigation.
    ///
    /// ⚠️ The navigation filter is installed here too (it was in viewDidLoad until 1.1): this runs before loadWebView,
    /// so Capacitor's FIRST load already passes through it — which the age gate needs to hold that load.
    override func capacitorDidLoad() {
        installMessageGate()
        bridge?.registerPluginInstance(EnoSignInPlugin())
        installNavigationFailureFilter()
        installShell()
        installAds()
    }

    /// True once Capacitor's `bridge` handler sits behind AppMessageGate. installAds refuses to run without it.
    private var messageGateInstalled = false

    /// ⛔ AN AD MUST NEVER REACH A NATIVE PLUGIN (1.4, with the ads). WebKit exposes every script message handler to EVERY
    /// frame of the page — cross-origin iframes included — and Capacitor's `bridge` handler (WebViewDelegationHandler,
    /// @capacitor/ios 8.4.3) checks neither the frame nor its origin: any script in an AdSense / SafeFrame iframe could post
    /// `{type:'message', pluginId:'Browser', methodName:'open', …}` and open a page, write Preferences, or call EnoSignIn.
    /// So the handler is swapped for GatedBridgeHandler, which forwards only what AppMessageGate.allowsBridge lets through
    /// to Capacitor's own handler — the same object, so plugin calls, callbacks and Capacitor's cleanUp (it removes the
    /// handler by NAME, which removes the proxy) are unchanged.
    /// ⚠️ FIRST in capacitorDidLoad, before any page exists (nothing can have posted yet), and before installAds, which
    /// refuses to run if this did not install: no gate, no ads.
    /// ⚠️ "bridge" is WebViewDelegationHandler's private `handlerName`; native-voice-capability.test.ts pins it.
    private func installMessageGate() {
        AppMessageGate.localOrigin = bridge?.config.localURL
        guard let ucc = webView?.configuration.userContentController,
              let capacitorHandler = (bridge as? CapacitorBridge)?.webViewDelegationHandler else {
            NSLog("⚡️  Message gate NOT installed: no WebView or Capacitor handler — the bridge answers every frame, so no ads")
            return
        }
        ucc.removeScriptMessageHandler(forName: "bridge")
        ucc.add(GatedBridgeHandler(capacitorHandler), name: "bridge")
        messageGateInstalled = true
    }

    /// Google's settings for an ads web view (developers.google.com/admob/ios/browser/webview/api-for-ads): `playsinline`
    /// video plays inline, `autoplay` video starts on its own. ⚠️ BOTH ARE ALREADY CAPACITOR'S DEFAULTS (CAPBridgeViewController
    /// .webViewConfiguration, @capacitor/ios 8.4.3, on every build since the first), so today this changes nothing on screen —
    /// the site's own autoplaying videos (card-video, the teacher strip) have played this way all along. They are set again
    /// here only so a Capacitor upgrade cannot drop them unseen. Applies to the ONE web view Capacitor builds from it.
    override func webViewConfiguration(for instanceConfiguration: InstanceConfiguration) -> WKWebViewConfiguration {
        let configuration = super.webViewConfiguration(for: instanceConfiguration)
        configuration.allowsInlineMediaPlayback = true
        configuration.mediaTypesRequiringUserActionForPlayback = []
        return configuration
    }

    /// ⛔ THE WEBSITE'S ADS, THROUGH GOOGLE'S WEBVIEW API FOR ADS — FOR THIS ONE WEB VIEW (1.4; owner, 2026-11-30: "ios and
    /// android apps next they should show ads too" → the website's own AdSense slots, non-personalised, NO tracking prompt).
    /// AdSense allows its ads inside an app's web view only when the app carries the Google Mobile Ads SDK and registers that
    /// web view. The site draws its slots only for a user agent carrying `EnoAds/1` (capacitor.config.ts appendUserAgent;
    /// src/lib/adsense.ts APP_ADS_UA_RE), so this registration and that token travel together
    /// (native-voice-capability.test.ts holds them).
    ///
    /// ⚠️ HERE, BEFORE THE FIRST LOAD, like the shell: Google asks for it "as early as possible", and what the SDK adds to the
    /// web view's user content controller reaches the first document only if it is there before that document starts.
    /// ⛔ BEHIND THE MESSAGE GATE (installMessageGate): an ad frame may talk to Google's SDK, which is what registration is
    /// for, but never to Capacitor or the shell. Google's own handlers are deliberately NOT gated — ad frames are their callers.
    /// ⛔ ONLY `webView`, Capacitor's: the app builds no other WKWebView (sign-in uses ASWebAuthenticationSession, outside
    /// links leave for Safari), and one added later is not registered — the site's sheets ask for no ad.
    /// ⛔ No App Tracking Transparency and no NSUserTrackingUsageDescription (owner): the site forces Advertising consent off
    /// in the app (src/lib/consent.ts isNativeContext), so the AdSense tag asks for non-personalised ads only.
    /// ⚠️ The AdMob app id is Info.plist GADApplicationIdentifier = the App target's ENO_ADMOB_APP_ID build setting, and the
    /// "Check AdMob app ID" build phase fails ANY build without a well-formed one. ⛔ No runtime check here, because none could
    /// run: with the SDK linked, a build whose GADApplicationIdentifier is empty dies at launch (SIGSEGV, measured on the
    /// iOS 26.5 simulator, 2026-11-30) before this controller had logged a line — a guard here was never reached.
    private func installAds() {
        guard let wv = webView else { return }
        guard messageGateInstalled else {
            NSLog("⚡️  Ads NOT installed: the message gate is not in place (an ad frame could reach the plugins)")
            return
        }
        MobileAds.shared.start(completionHandler: nil)
        MobileAds.shared.register(wv)
    }

    /// Before the first load, like the filter: the first document must already see `__enoShell`, and WebKit reads the menu
    /// delegate's methods when it is assigned.
    private func installShell() {
        guard shell == nil, let wv = webView else { return }
        let shell = EnoShell(host: self, webView: wv)
        shell.isBlocked = { [weak self] in
            guard let self else { return true }
            return !self.ageGate.isAllowed || self.ageCover.superview != nil || self.ageBlockController != nil
        }
        shell.installEarly()
        self.shell = shell
    }

    override func viewDidLoad() {
        // Fallback, BEFORE super (which starts the first load): capacitorDidLoad has already installed it — Capacitor's
        // loadView sets the WebView and its delegate before calling it — so this is a no-op unless that ever changes.
        installNavigationFailureFilter()
        super.viewDidLoad()
        configureNativeFeel()
        shell?.installViews()
        ageGate.onChange = { [weak self] state, previous in self?.ageGateChanged(state, previous: previous) }
        ageGate.check(presenter: self) // once per cold launch; the block screen's Try again asks again
        scheduleWatchdog(after: 3.0)
        // UIKit does NOT call viewDidAppear on background→foreground, so the blank-page re-check
        // must hang off the app lifecycle.
        foregroundObserver = NotificationCenter.default.addObserver(
            forName: UIApplication.didBecomeActiveNotification, object: nil, queue: .main
        ) { [weak self] _ in
            // Fresh foreground → fresh recovery budget. Without this reset a sustained pure-blank
            // outage (wv.url stays nil) drives reloadAttempts to 6 on the nil-url path — which
            // short-circuits BEFORE the JS-probe branch that is the only place resetting it — and
            // the `reloadAttempts < 6` guard in reloadFromServer then freezes the watchdog for good:
            // when the network returns and the user re-opens the app, recoverIfBlank hits url==nil →
            // reloadFromServer → guard blocks → the app stays blank until force-quit. Re-engagement
            // must always earn a new budget.
            self?.reloadAttempts = 0
            self?.scheduleWatchdog(after: 1.5)
        }
    }

    deinit {
        if let foregroundObserver {
            NotificationCenter.default.removeObserver(foregroundObserver)
        }

        urlObservation?.invalidate()
        webView?.configuration.userContentController.removeScriptMessageHandler(forName: "enoRefreshDone")
    }

    /// Make the WebView behave like a native iOS app instead of a page in a browser.
    private func configureNativeFeel() {
        guard let wv = webView else { return }
        // The #1 gesture iOS users expect: swipe from the left edge to go back (and right edge to go
        // forward), driven through the app's History-API routing. Turns the WebView's back/forward
        // into the system interactive-pop-gesture feel.
        wv.allowsBackForwardNavigationGestures = true
        // No Safari-style long-press link "peek/pop" preview — native apps don't reveal a web
        // preview card when you hold a link.
        wv.allowsLinkPreview = false
        // Tap the status bar to scroll the current view to the top (standard iOS behaviour).
        wv.scrollView.scrollsToTop = true
        // The page owns horizontal layout; never let the native scroll view rubber-band sideways
        // (that horizontal give is a dead giveaway of a WebView).
        wv.scrollView.alwaysBounceHorizontal = false
        wv.scrollView.bounces = true

        // Scroll the page to put the keyboard away. Until now there was NO dismissal gesture at all:
        // Capacitor's Keyboard plugin forces `hideFormAccessoryBar = YES` (Keyboard.m:187), so there
        // is no "Done" bar either — a long form could leave the user stuck behind a keyboard covering
        // half the screen with nothing to tap.
        //
        // ⚠️ `.onDrag`, NOT `.interactive`, and the reason is this app's keyboard bridge — do not
        // "upgrade" it. The web side models the keyboard geometry itself (CSS vars via
        // use-virtual-keyboard, fed by the plugin because config sets Keyboard resize:'none'), and
        // the plugin subscribes to UIKeyboardWill/DidShow + Will/DidHide ONLY — it explicitly REMOVES
        // the WebView's UIKeyboardWillChangeFrame observers (Keyboard.m:189-199). An `.interactive`
        // drag is reported almost entirely as a stream of ChangeFrame notifications, so nothing would
        // reach the web app while the finger moves: the keyboard would slide away under a layout
        // still holding its full bottom inset, and a drag that is aborted or dropped mid-way (a known
        // WKWebView weak spot, since the keyboard and the web content are in different processes)
        // would strand that inset with no event left to clear it. `.onDrag` fires once, at
        // willBeginDragging, and produces a clean UIKeyboardWillHide → `keyboardWillHide` →
        // setNativeKeyboard(false, 0), so the web layout and the keyboard animate together.
        //
        // Safe alongside the UIRefreshControl below: the two are driven by the same drag but neither
        // consumes it. The dismissal happens as dragging begins; the refresh control keeps tracking
        // the same finger and still commits if the pull passes its threshold.
        wv.scrollView.keyboardDismissMode = .onDrag

        // Native pull-to-refresh: a real UIRefreshControl on the WebView's scroll view (the native
        // spinner, not a web imitation). On pull we ask the web app to soft-refresh the current view
        // via an event it listens for (router.refresh(), see native-bootstrap) — no full reload, so
        // SPA state and scroll position survive. The web side needs top-overscroll enabled
        // (globals.css html.native-ios) for the control to be reachable.
        refreshControl.addTarget(self, action: #selector(handlePullRefresh), for: .valueChanged)
        wv.scrollView.refreshControl = refreshControl

        // Web → native handshake for pull-to-refresh: the web posts `enoRefreshDone` when the RSC
        // re-fetch actually settles (native-bootstrap wraps router.refresh() in a transition), so we
        // retract the spinner THEN — matching the moment content updates, instead of the old flat
        // 0.9s guess that on a slow network left the spinner gone while content was still stale.
        // Registered through a weak proxy: userContentController holds its handlers strongly, so
        // adding `self` directly would form a controller → webView → VC retain cycle (benign for a
        // root VC that lives the whole app, but avoided). Removed in deinit.
        wv.configuration.userContentController.add(WeakScriptMessageHandler(self), name: "enoRefreshDone")

        // Track where the user actually is, so the blank-page watchdog can restore THAT page rather
        // than teleporting them to the home feed (see reloadFromServer). WKWebView's `url` is
        // KVO-compliant and also updates on History-API pushState/replaceState, so this follows SPA
        // route changes too — and it needs no WKNavigationDelegate, which the Capacitor bridge owns.
        urlObservation = wv.observe(\.url, options: [.initial, .new]) { [weak self] observed, _ in
            self?.rememberURL(observed.url)
        }
    }

    /// Record a URL worth returning to. Deliberately narrow: only first-party https pages, never the
    /// local offline/error bundle (capacitor:// or file://), and never an auth callback — a PKCE code
    /// is single-use, so replaying `/auth/callback?code=…` after a crash would land on an error page
    /// instead of where the user was. Skipping those keeps the PREVIOUS good URL as the target.
    private func rememberURL(_ url: URL?) {
        guard let url,
              url.scheme == "https",
              let host = url.host?.lowercased(),
              Self.firstPartyHosts.contains(host) else { return }
        if url.path.hasPrefix("/auth/") || url.path.hasPrefix("/api/") { return }
        lastGoodURL = url
        // A committed first-party page is proof the WebView made real progress (recovery landed, or
        // ordinary SPA navigation), so refresh the recovery budget here too: a LATER drop then earns
        // the full retry count again instead of inheriting a spent counter. Between this and the
        // didBecomeActive reset, the 6-try cap still throttles a truly dead network within one
        // foreground session, but can never wedge the recovery loop permanently.
        reloadAttempts = 0
    }

    @objc private func handlePullRefresh() {
        guard ageGate.isAllowed else { refreshControl.endRefreshing(); return }
        refreshGeneration += 1
        let generation = refreshGeneration
        // Tag the pull with its generation so the web can echo it back on `enoRefreshDone` and we
        // only ever retract the spinner for THIS pull (see the message handler).
        webView?.evaluateJavaScript("window.dispatchEvent(new CustomEvent('eno:native-refresh',{detail:{gen:\(generation)}}))", completionHandler: nil)
        // Safety CEILING only. The spinner is normally retracted by the web's `enoRefreshDone`
        // message the instant router.refresh() settles (see the message handler below); this
        // timeout just guarantees it can never stick if that message never arrives — an older web
        // bundle that doesn't post it, a failed refetch, or offline. Generous so a genuinely slow
        // refresh isn't cut short.
        DispatchQueue.main.asyncAfter(deadline: .now() + 12.0) { [weak self] in
            self?.endRefresh(generation: generation)
        }
    }

    /// Retract the pull-to-refresh spinner — but only for the pull that armed this call. A newer
    /// pull has already bumped refreshGeneration, so a stale ceiling timer or a stale done-message
    /// from a previous pull is dropped here rather than cutting the newer pull's spinner short.
    private func endRefresh(generation: Int) {
        guard generation == refreshGeneration else { return }
        refreshControl.endRefreshing()
    }

    // First presentation only (foreground returns are covered by the didBecomeActive observer).
    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        // A block decided before this view reached a window could not be presented then; present it now.
        if case let .blocked(reason) = ageGate.state, ageBlockController == nil { showAgeBlock(reason) }
        scheduleWatchdog(after: 1.5)
    }

    private func scheduleWatchdog(after delay: TimeInterval) {
        watchdogGeneration += 1
        let generation = watchdogGeneration
        DispatchQueue.main.asyncAfter(deadline: .now() + delay) { [weak self] in
            guard let self = self, generation == self.watchdogGeneration else { return }
            self.recoverIfBlank()
        }
    }

    private func recoverIfBlank() {
        // A held load is not a blank page to recover: retrying it would only be cancelled again and spend the budget.
        guard ageGate.isAllowed, let wv = webView else { return }
        // Still fetching the first response → give it more time.
        if wv.isLoading { scheduleWatchdog(after: 2.0); return }
        // No URL and not loading → the provisional load failed. Reload from server.
        if wv.url == nil { reloadFromServer(); return }
        // URL present, but that alone is NOT proof of health (audit #92): when the
        // render process is jetsammed under memory pressure the WKWebView keeps a
        // stale non-nil url while showing a blank page. Capacitor owns the
        // navigationDelegate (so we can't add webContentProcessDidTerminate without
        // stomping the bridge) — instead probe the live process with a trivial JS
        // eval. A dead process makes the eval error; that IS the crash signal.
        wv.evaluateJavaScript("1") { [weak self] _, error in
            guard let self = self else { return }
            if error != nil { self.reloadFromServer() } else { self.reloadAttempts = 0 }
        }
    }

    /// ⚠️ "YOU'RE OFFLINE" WAS SHOWING TO PEOPLE WHO WERE ONLINE (owner, 2026-07-27, with full
    /// signal and Wi-Fi in the screenshot: "often see this in mobile version").
    ///
    /// Capacitor's WebViewDelegationHandler navigates to `errorPath` on ANY navigation failure, with
    /// no inspection of the error at all — both callbacks are literally
    /// `if let errorURL = bridge?.config.errorPathURL { webView.load(URLRequest(url: errorURL)) }`.
    /// But `NSURLErrorCancelled (-999)` is not a failure in the sense a user would recognise: WebKit
    /// raises it whenever a load is SUPERSEDED — tapping a second link while the first is still in
    /// flight, a client-side route change interrupting a pending navigation, a redirect racing a tap.
    /// On a phone that is ordinary behaviour, several times a session, and each one threw up the
    /// offline screen for about a second and a half before error.html's own probe recovered.
    ///
    /// So the page was telling the truth about a network error that had not happened. This filter
    /// swallows exactly the two benign codes and forwards everything else untouched, so a REAL
    /// outage still shows the offline page and still self-heals.
    ///
    /// ⚠️ IT IS A FORWARDING PROXY, not a replacement. The file's own note that "Capacitor owns the
    /// navigationDelegate" is why: the bridge's handler implements a dozen callbacks this shell must
    /// not reimplement (the JS bridge's own load state among them). NSObject message forwarding
    /// (`forwardingTarget(for:)`) hands every selector we do NOT define straight to the original, so
    /// adding a Capacitor callback later needs no change here.
    private func installNavigationFailureFilter() {
        guard navigationFilter == nil else { return }
        guard let webView = self.webView, let inner = webView.navigationDelegate else {
            NSLog("⚡️  Navigation filter NOT installed: no WebView or delegate yet — loads are not held")
            return
        }
        let filter = NavigationFailureFilter(inner: inner)
        filter.holdsAppLoads = { [weak self] in !(self?.ageGate.isAllowed ?? true) }
        filter.onHeldLoad = { [weak self] url in self?.heldURL = url }
        navigationFilter = filter // the WebView holds its delegate WEAKLY; this owns it
        webView.navigationDelegate = filter
    }

    /// Re-opens the site once Apple's answer proves 18+, or blanks it and puts up the block screen. Opening loads a held
    /// navigation if there is one, else — when no page of the site is showing (blanked, or never loaded) — where the
    /// user last was, else Capacitor's start URL (the web's boot code reads a launch deep link through App.getLaunchUrl).
    private func ageGateChanged(_ state: AgeGate.State, previous: AgeGate.State) {
        switch state {
        case .pending:
            if ageCover.superview == nil {
                view.endEditing(true) // no keyboard left typing into the page underneath
                ageCover.frame = view.bounds
                view.addSubview(ageCover)
            }
            shell?.dropLaunchCover() // the launch picture never sits on, or outlives, a closing gate
            return
        case .allowed:
            ageCover.removeFromSuperview()
            // Already open (a check that found nothing to ask): nothing to reload.
            guard previous != .allowed else { return }
            let showingSite = ["http", "https"].contains(webView?.url?.scheme?.lowercased() ?? "")
            let target = heldURL ?? (showingSite ? nil : lastGoodURL ?? bridge?.config.appStartServerURL)
            heldURL = nil
            // Dismissed FROM ITS PRESENTER: after Try again, Apple's sheet is presented BY the block screen, and dismiss
            // sent to the block screen would close only that sheet (opus, review round 7). The recorded screen, or one
            // whose present is still finishing (recorded only in its completion).
            if let block = ageBlockController ?? presentedViewController as? AgeGateBlockViewController {
                block.presentingViewController?.dismiss(animated: true)
            }
            ageBlockController = nil
            reloadAttempts = 0
            if let target, let wv = webView { _ = wv.load(URLRequest(url: target)) }
            scheduleWatchdog(after: 3.0)
        case let .blocked(reason):
            shell?.dropLaunchCover()
            // The site loads before Apple answers (it is not held at launch): never leave it running — or still loading —
            // behind the screen. ⚠️ about:blank is not an app URL, so Capacitor's own policy CANCELS it (measured: the
            // page stayed https://eno.vn/); the filter lets exactly this one through.
            if let wv = webView {
                wv.stopLoading()
                navigationFilter?.allowsNextBlank = true
                wv.loadHTMLString("", baseURL: nil)
            }
            #if DEBUG
            DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) { [weak self] in
                AgeGateLog.step("behind the block screen: \(self?.webView?.url?.absoluteString ?? "nil")")
            }
            #endif
            // Also after a SAME verdict: setting `reason` re-renders, which gives "Try again" back and stops its spinner.
            showAgeBlock(reason)
        }
    }

    /// Presents the block screen, or updates the one showing. ⚠️ Apple's sheet may still be on screen or dismissing
    /// when its answer arrives, and UIKit DROPS a present that collides with it — so wait until nothing is presented,
    /// and count the screen as shown only once UIKit has shown it (a dropped present leaves the loads held behind a
    /// blank page with no Try again).
    private func showAgeBlock(_ reason: AgeGate.BlockReason) {
        if let shown = ageBlockController {
            shown.reason = reason
            return
        }
        let retry = { [weak self] in
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.3) {
                guard let self, self.ageBlockController == nil, case let .blocked(current) = self.ageGate.state else { return }
                self.showAgeBlock(current)
            }
        }
        guard viewIfLoaded?.window != nil, presentedViewController == nil, transitionCoordinator == nil else {
            retry()
            return
        }
        let block = AgeGateBlockViewController(reason: reason)
        block.onTryAgain = { [weak self, weak block] in
            guard let self, let block else { return }
            self.ageGate.check(presenter: block)
        }
        present(block, animated: false) { [weak self, weak block] in
            guard let self, let block, self.presentedViewController === block else { return }
            self.ageBlockController = block
        }
        retry() // a no-op once the completion above has recorded it
    }

    private func reloadFromServer() {
        guard ageGate.isAllowed, let wv = webView, reloadAttempts < 6 else { return }
        reloadAttempts += 1
        // Recover to WHERE THE USER WAS. Jetsam kills the web content process routinely while the
        // app is backgrounded, so this path fires in ordinary use — not just on a broken first load
        // — and reloading the site root would silently drop someone out of a half-written listing
        // back onto the home feed. After two failed attempts, stop trusting the deep URL (it may be
        // the thing that can't load) and fall back to the configured server root.
        let target = (reloadAttempts <= 2 ? lastGoodURL : nil) ?? bridge?.config.serverURL
        if let target {
            _ = wv.load(URLRequest(url: target))
        } else {
            wv.reload()
        }
        scheduleWatchdog(after: min(2.0 + Double(reloadAttempts), 6.0))
    }
}

// MARK: - Pull-to-refresh completion bridge

extension MainViewController: WKScriptMessageHandler {
    func userContentController(_ userContentController: WKUserContentController, didReceive message: WKScriptMessage) {
        // The web posts this the instant its pull-to-refresh RSC re-fetch settles, echoing back the
        // generation we tagged the pull with. Act ONLY on a gen-tagged payload so a stale done from
        // a previous pull (bridge latency on a rapid double-pull) can never retract a newer pull's
        // spinner. In remote-server mode the web is always the latest deploy, so it always sends
        // {gen}; a malformed/absent payload is ignored and the 12s ceiling is the sole fallback.
        // ⛔ The app's own top-level page only (AppMessageGate): an ad or an embed must not retract the spinner.
        guard AppMessageGate.allowsApp(message) else { return }
        if message.name == "enoRefreshDone", let gen = (message.body as? [String: Any])?["gen"] as? Int {
            endRefresh(generation: gen)
        }
    }
}

/// Weak proxy so registering a VC as a WKScriptMessageHandler doesn't retain-cycle the WebView's
/// userContentController (which holds its handlers strongly).
private final class WeakScriptMessageHandler: NSObject, WKScriptMessageHandler {
    private weak var target: WKScriptMessageHandler?
    init(_ target: WKScriptMessageHandler) { self.target = target }
    func userContentController(_ userContentController: WKUserContentController, didReceive message: WKScriptMessage) {
        target?.userContentController(userContentController, didReceive: message)
    }
}


// MARK: - Which frames may message native code

/// ⛔ ONE RULE FOR EVERY SCRIPT MESSAGE HANDLER THIS APP INSTALLS — Capacitor's `bridge` (GatedBridgeHandler), the shell's
/// five (EnoShell) and `enoRefreshDone` — because WebKit hands each of them messages from EVERY frame, cross-origin ad
/// iframes included (1.4 shows AdSense in this web view).
///
/// THE RULE: the MAIN frame only, and only when its security origin is the app's own:
///   · allowsApp — https://eno.vn or https://www.eno.vn, default port (NavigationFailureFilter.appHosts; a DEBUG build
///     launched with ENO_DEV_HOST adds localhost for the simulator preview). For the shell and enoRefreshDone.
///   · allowsBridge — that, or Capacitor's own local origin (bridge.config.localURL = capacitor://localhost), because the
///     bundled offline page (error.html) and the local shell (index.html) read Preferences and App.getLaunchUrl over the
///     bridge from there. Only the bundle is served on that scheme, and only as a top-level page.
///
/// ⚠️ NO SUBFRAME AT ALL, NOT EVEN A SAME-ORIGIN eno.vn ONE — and nothing of ours needs one. Every native call the site makes
/// starts in the top document: Capacitor's JS (native-bridge.js, the plugin headers, nativePromise) and the shell's
/// `__enoShell` are document-start scripts injected forMainFrameOnly, so a subframe has neither; and the app's own iframes —
/// the page sheet (app-sheet-host.tsx) and the voice guide (concierge-frame.tsx) — talk to their parent with DOM events and
/// window.postMessage, and the parent's code makes the native call. (Read 2026-11-30; a frame that ever needs native code
/// directly should go through its parent the same way, not widen this.)
/// ⚠️ Google Mobile Ads' own handlers are NOT gated: ad frames are exactly who they exist for, and they reach only the SDK.
enum AppMessageGate {
    /// Capacitor's local origin, from bridge.config.localURL (MainViewController.installMessageGate).
    static var localOrigin: URL?

    static func allowsApp(_ message: WKScriptMessage) -> Bool {
        let frame = message.frameInfo
        guard frame.isMainFrame else { return false }
        let origin = frame.securityOrigin
        let host = origin.host.lowercased()
        guard NavigationFailureFilter.appHosts.contains(host) else { return false }
        #if DEBUG
        if host == "localhost" { return true } // only in appHosts for a DEBUG launch with ENO_DEV_HOST (a local preview)
        #endif
        return origin.protocol.lowercased() == "https" && (origin.port == 0 || origin.port == 443)
    }

    static func allowsBridge(_ message: WKScriptMessage) -> Bool {
        if allowsApp(message) { return true }
        guard message.frameInfo.isMainFrame, let local = localOrigin,
              let scheme = local.scheme?.lowercased(), let host = local.host?.lowercased() else { return false }
        let origin = message.frameInfo.securityOrigin
        return origin.protocol.lowercased() == scheme && origin.host.lowercased() == host
    }

    static func refused(_ message: WKScriptMessage) {
        #if DEBUG
        let o = message.frameInfo.securityOrigin
        NSLog("⚡️  Message gate refused '%@' from %@://%@:%d (main frame: %d)", message.name, o.protocol, o.host, o.port,
              message.frameInfo.isMainFrame ? 1 : 0)
        #endif
    }
}

/// Capacitor's `bridge` handler behind AppMessageGate.allowsBridge. Holds it WEAKLY: the CapacitorBridge owns it (its
/// `webViewDelegationHandler`), and the user content controller holds this proxy strongly.
private final class GatedBridgeHandler: NSObject, WKScriptMessageHandler {
    private weak var inner: WKScriptMessageHandler?
    init(_ inner: WKScriptMessageHandler) { self.inner = inner }
    func userContentController(_ userContentController: WKUserContentController, didReceive message: WKScriptMessage) {
        guard AppMessageGate.allowsBridge(message) else { AppMessageGate.refused(message); return }
        inner?.userContentController(userContentController, didReceive: message)
    }
}

// MARK: - Benign navigation failures

/// A WKNavigationDelegate that forwards everything to Capacitor's handler except failures that are
/// not failures. See `installNavigationFailureFilter` for the full reasoning.
private final class NavigationFailureFilter: NSObject, WKNavigationDelegate {
    private let inner: WKNavigationDelegate
    /// True while the age gate is closed (MainViewController.ageGate): every main-frame load of an app host is
    /// cancelled and reported to `onHeldLoad` instead. The cancel surfaces as error 102, which `isBenign` swallows,
    /// so Capacitor never swaps in its offline page.
    var holdsAppLoads: (() -> Bool)?
    var onHeldLoad: ((URL) -> Void)?
    /// One-shot, set by the age gate's block: the next main-frame about:blank is allowed here, before Capacitor's
    /// handler, which cancels every top-level URL that is not the app's (and would hand about:blank to the system).
    var allowsNextBlank = false

    init(inner: WKNavigationDelegate) {
        self.inner = inner
        super.init()
    }

    /// Every selector this class does not implement goes straight to Capacitor's handler.
    override func forwardingTarget(for aSelector: Selector!) -> Any? {
        inner.responds(to: aSelector) ? inner : super.forwardingTarget(for: aSelector)
    }

    override func responds(to aSelector: Selector!) -> Bool {
        super.responds(to: aSelector) || inner.responds(to: aSelector)
    }

    /// ⚠️ ONLY these two, and deliberately not `-1005` (connection lost) or `-1009` (not connected):
    /// those ARE network failures and the offline page — which probes and returns on its own — is the
    /// right answer for them. Widening this list would hide real outages behind a blank screen.
    ///   · NSURLErrorCancelled (-999): the load was superseded or deliberately stopped.
    ///   · WebKitErrorFrameLoadInterruptedByPolicyChange (102): a navigation the policy delegate
    ///     turned into something else (a download, an external scheme). Nothing broke.
    private func isBenign(_ error: Error) -> Bool {
        let e = error as NSError
        if e.domain == NSURLErrorDomain && e.code == NSURLErrorCancelled { return true }
        if e.domain == "WebKitErrorDomain" && e.code == 102 { return true }
        return false
    }

    /// The hosts that may render in this WebView — byte-for-byte `allowNavigation` in capacitor.config.ts.
    /// eno.vn is the app (server.url); www.eno.vn only 308s to it.
    static let appHosts: Set<String> = {
        var hosts: Set<String> = ["eno.vn", "www.eno.vn"]
        #if DEBUG
        // Simulator testing against a local preview only: a DEBUG build launched with ENO_DEV_HOST (simctl
        // SIMCTL_CHILD_ENO_DEV_HOST=1) also renders localhost. Compiled out of every Release/App Store build.
        if ProcessInfo.processInfo.environment["ENO_DEV_HOST"] != nil { hosts.insert("localhost") }
        #endif
        return hosts
    }()

    /// ⛔ EXACT HOSTS, NOT A PREFIX (security, 2026-10-06). Capacitor treats any URL whose STRING merely starts
    /// with `server.url` as the app itself (WebViewDelegationHandler: `navURL.absoluteString.starts(with:
    /// serverURL.absoluteString)`), and iOS injects the native bridge into every page the WebView renders. With
    /// server.url = https://eno.vn that let https://eno.vn.attacker.example/… and https://eno.vn@attacker.example/…
    /// load INSIDE the app with every plugin callable. Here a top-level http(s) navigation to any other host
    /// leaves for the system — exactly what Capacitor already does for every other outside host — before
    /// Capacitor's own check runs. Subframes (embeds, the Turnstile challenge) and non-http schemes (the bundled
    /// offline page, about:blank) go to Capacitor untouched. Server.url keeps NO trailing slash on purpose: the
    /// capacitor:// file-fetch CORS check depends on it, so the prefix check cannot simply be made stricter there.
    func webView(_ webView: WKWebView, decidePolicyFor navigationAction: WKNavigationAction, decisionHandler: @escaping (WKNavigationActionPolicy) -> Void) {
        if allowsNextBlank, navigationAction.request.url?.absoluteString == "about:blank",
           navigationAction.targetFrame == nil || navigationAction.targetFrame?.isMainFrame == true {
            allowsNextBlank = false
            decisionHandler(.allow)
            return
        }
        if let url = navigationAction.request.url,
           let scheme = url.scheme?.lowercased(), scheme == "http" || scheme == "https",
           navigationAction.targetFrame == nil || navigationAction.targetFrame?.isMainFrame == true,
           !Self.appHosts.contains(url.host?.lowercased() ?? "") {
            if UIApplication.shared.applicationState == .active {
                UIApplication.shared.open(url, options: [:], completionHandler: nil)
            }
            decisionHandler(.cancel)
            return
        }
        if let url = navigationAction.request.url,
           let scheme = url.scheme?.lowercased(), scheme == "http" || scheme == "https",
           navigationAction.targetFrame == nil || navigationAction.targetFrame?.isMainFrame == true,
           holdsAppLoads?() == true {
            onHeldLoad?(url)
            decisionHandler(.cancel)
            return
        }
        // Capacitor's handler implements this variant (and not the `preferences:` one), so the call lands; the nil
        // branch only keeps WebKit's must-call-the-handler contract if that ever changes.
        if inner.webView?(webView, decidePolicyFor: navigationAction, decisionHandler: decisionHandler) == nil {
            decisionHandler(.allow)
        }
    }

    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error) {
        if isBenign(error) { return }
        inner.webView?(webView, didFail: navigation, withError: error)
    }

    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
        if isBenign(error) { return }
        inner.webView?(webView, didFailProvisionalNavigation: navigation, withError: error)
    }
}
