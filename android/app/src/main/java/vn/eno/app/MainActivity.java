package vn.eno.app;

import android.content.Intent;
import android.graphics.Bitmap;
import android.net.Uri;
import android.content.Context;
import android.os.Bundle;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewConfiguration;
import android.view.ViewGroup;
import android.webkit.CookieManager;
import android.webkit.JavascriptInterface;
import android.webkit.WebResourceError;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebSettings;
import android.webkit.WebView;

import androidx.activity.EdgeToEdge;
import androidx.core.splashscreen.SplashScreen;
import androidx.core.content.ContextCompat;
import androidx.core.view.ViewCompat;
import androidx.core.view.WindowInsetsCompat;
import androidx.swiperefreshlayout.widget.SwipeRefreshLayout;

import com.getcapacitor.BridgeActivity;
import com.getcapacitor.BridgeWebViewClient;
import com.google.android.gms.ads.MobileAds;

import java.io.ByteArrayOutputStream;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.HashSet;
import java.util.Locale;
import java.util.Set;

/**
 * Native pull-to-refresh on Android: wrap Capacitor's WebView in a SwipeRefreshLayout (the real
 * Material refresh spinner). On pull we fire the SAME `eno:native-refresh` event the iOS
 * UIRefreshControl uses — native-bootstrap soft-refreshes the route via router.refresh() (no full
 * reload). The pull only engages when the WebView is scrolled to the very top AND the page hasn't
 * disabled it via the EnoNative bridge (inner scrollers — chat thread, video feed, map pan — sit
 * at webView scrollY 0, so scroll position alone can't tell "top of page" from "top of page with
 * an inner scroller under the finger").
 *
 * It also narrows Capacitor's server.errorPath to genuine network failures — see the comment on the
 * BridgeWebViewClient swap in onCreate — and makes deep links work even while the WebView is not
 * on the app's origin (https://eno.vn), e.g. on the local offline page (see onNewIntent).
 */
public class MainActivity extends BridgeActivity {
    /**
     * ⛔ A SIDEWAYS DRAG IS NEVER A PULL (owner, 2026-11-23: "on android product image swipe is very bad make it frictionless
     * smooth"). SwipeRefreshLayout starts its pull as soon as the finger has gone touch-slop DOWNWARD while the page is at its
     * top — it never looks at the horizontal travel. A listing page opens at the top with its photo strip there, and a thumb
     * swiping photos always drifts a little downward: the layout intercepted the gesture, the WebView got ACTION_CANCEL, and the
     * strip did not move. Measured in the Play app (adb swipe on a 10-photo gallery): flat → photo 2, drifting up → photo 2,
     * drifting 30 CSS px down → touchcancel, still photo 1. The same theft hit the home page's sideways rows at the top.
     * So a gesture whose horizontal travel passes touch slop first, and leads, is declined for its whole length: super never
     * sees another MOVE until the next DOWN, so it cannot start dragging. A pull that leads downward is untouched.
     */
    static final class SidewaysAwareRefreshLayout extends SwipeRefreshLayout {
        private final int touchSlop;
        private float downX;
        private float downY;
        private boolean sideways;

        SidewaysAwareRefreshLayout(Context context) {
            super(context);
            touchSlop = ViewConfiguration.get(context).getScaledTouchSlop();
        }

        @Override
        public boolean onInterceptTouchEvent(MotionEvent ev) {
            switch (ev.getActionMasked()) {
                case MotionEvent.ACTION_DOWN:
                    downX = ev.getX();
                    downY = ev.getY();
                    sideways = false;
                    break;
                case MotionEvent.ACTION_MOVE:
                    if (sideways) return false;
                    final float dx = Math.abs(ev.getX() - downX);
                    final float dy = Math.abs(ev.getY() - downY);
                    if (dx > touchSlop && dx > dy) {
                        sideways = true;
                        return false;
                    }
                    break;
                default:
                    break;
            }
            return super.onInterceptTouchEvent(ev);
        }
    }

    private SwipeRefreshLayout swipeRefresh;

    // Written from the WebView's JS thread, read on the UI thread during touch dispatch.
    private volatile boolean ptrEnabled = true;

    /**
     * Bumped on every pull so a stale safety-ceiling timer — or a late refreshDone from a PREVIOUS
     * pull on a rapid double-pull — can't retract a NEWER pull's spinner. Written on the UI thread
     * (the refresh listener), read from the WebView's JS thread (the bridge), hence volatile.
     */
    private volatile int refreshGeneration = 0;

    /**
     * False until super.onCreate() has returned. BridgeActivity.load() calls onNewIntent(getIntent())
     * from INSIDE onCreate to deliver the cold-start link; that path must stay exactly as it was —
     * the web app consumes it through App.getLaunchUrl() with a sessionStorage once-guard, and
     * stepping in there would race Capacitor's own initial load.
     */
    private boolean started = false;

    /**
     * The main-frame URL the WebView is navigating TO, or null when nothing is in flight. getUrl()
     * still reports the OLD page until the new document commits, so without this a link arriving
     * during a hop between eno.vn and the offline page (either way) would be judged against the
     * document we are leaving.
     */
    private volatile String pendingUrl = null;

    /**
     * ⛔ THE BRIDGE ORIGIN'S HOST: eno.vn, THE APEX, AND NOTHING ELSE — back from www.eno.forum on
     * 2026-10-06 (owner: "ship both with eno.vn"; the app is published by the licensed eno.vn
     * company and may not render the services edition). Android injects Capacitor into exactly ONE
     * origin, the one capacitor.config.ts server.url names, and on this domain that is the apex:
     * https://www.eno.vn 308s to it, so www is never the committed document. Every shortcut target
     * is built from MARKET_ORIGIN, and server.url must stay byte-identical to it.
     *
     * ⚠️ www.eno.vn IS DELIBERATELY NOT IN MARKET_HOSTS. It can only ever be a navigation still in
     * flight, and while one is, the document that would receive appUrlOpen is about to be replaced —
     * webCanRouteDeepLink must answer "no" so the link is loaded natively instead.
     */
    private static final Set<String> MARKET_HOSTS = new HashSet<>(Arrays.asList("eno.vn"));
    /**
     * The hosts an EXTERNAL intent may load into this WebView: the bridge origin, plus www.eno.vn,
     * which 308s onto it.
     *
     * ⛔ eno.forum IS NOT HERE AND MUST NEVER BE. webView.loadUrl() is an app-initiated load, which
     * the WebView does not run past shouldOverrideUrlLoading (only its redirects), so
     * allowNavigation cannot stop it — a forum host in this set would render the forum in-app for
     * any intent that names one. A forum link resolves to null instead and travels the untouched
     * Capacitor path (appUrlOpen) to native-bootstrap's routeDeepLink, whose job is to send it to
     * the system browser.
     */
    private static final Set<String> FIRST_PARTY_HOSTS = new HashSet<>(Arrays.asList("eno.vn", "www.eno.vn"));
    private static final String MARKET_ORIGIN = "https://eno.vn";

    /**
     * JS bridge (window.EnoNative). addJavascriptInterface is safe here: minSdk 24 (>= 17, so only
     * @JavascriptInterface methods are exposed) and allowNavigation pins in-WebView navigation to
     * eno.vn (www.eno.vn 308s to it) — first-party only; eno.forum leaves for the system browser.
     * Note the interface is injected into EVERY document in the WebView, not only the Capacitor
     * bridge origin — the local offline page gets it too — and it carries just setPtrEnabled and
     * refreshDone.
     */
    private class EnoNativeBridge {
        @JavascriptInterface
        public void setPtrEnabled(boolean enabled) {
            ptrEnabled = enabled;
        }

        /**
         * Pull-to-refresh completion handshake (mirrors iOS's `enoRefreshDone` script message). The
         * web calls this the instant its RSC re-fetch settles — router.refresh() is otherwise
         * fire-and-forget, which is why the spinner used to retract on a flat 900ms guess that on a
         * slow network vanished while content was still stale. `gen` is the generation we tagged the
         * pull with, so a stale completion can't cut a newer pull short.
         *
         * ⚠️ @JavascriptInterface methods run on the WebView's JS thread — every View touch must be
         * posted to the UI thread.
         *
         * Reachable from every document in the WebView (the interface is injected per WebView, not
         * per origin), same as setPtrEnabled above. That is acceptable for the same reason:
         * allowNavigation pins this WebView to eno.vn, and the whole capability is "retract a
         * refresh spinner" — a cosmetic native-UI effect with no data access, gated further by the
         * generation check below.
         */
        @JavascriptInterface
        public void refreshDone(int gen) {
            runOnUiThread(() -> endRefresh(gen));
        }
    }

    /**
     * Retract the pull-to-refresh spinner, but only for the pull that armed this call — a newer pull
     * has already bumped refreshGeneration. UI thread only.
     */
    private void endRefresh(int generation) {
        if (generation != refreshGeneration || swipeRefresh == null) return;
        swipeRefresh.setRefreshing(false);
    }

    /**
     * ⛔ THE WEBSITE'S ADS, THROUGH GOOGLE'S WEBVIEW API FOR ADS — FOR THIS ONE WEB VIEW (owner, 2026-11-30: "ios and android
     * apps next they should show ads too" → the website's own AdSense slots, non-personalised, no prompt). AdSense allows its
     * ads inside an app's web view only when the app carries the Google Mobile Ads SDK and registers that web view
     * (developers.google.com/admob/android/browser/webview/api-for-ads). The site draws its slots only for a user agent
     * carrying `EnoAds/1` (capacitor.config.ts appendUserAgent; src/lib/adsense.ts APP_ADS_UA_RE), so this registration and
     * that token travel together (native-voice-capability.test.ts holds them).
     *
     * ⛔ ONE WEB VIEW: Capacitor's. The app opens no other WebView (sign-in and outside links leave for Custom Tabs or the
     * system browser); one added later is not registered — the site's sheets ask for no ad.
     *
     * ⚠️ THE FOUR SETTINGS GOOGLE ASKS FOR ARE ALREADY CAPACITOR'S, and are set again here only so a Capacitor upgrade cannot
     * drop them unseen. @capacitor/android 8.4.3 sets them on every launch: Bridge.initWebView → JavaScript, DOM storage and
     * setMediaPlaybackRequiresUserGesture(false); Bridge.Builder.create → MockCordovaWebViewImpl.init →
     * CapacitorCordovaCookieManager → setAcceptThirdPartyCookies(webView, true). Re-applying the same values changes nothing:
     * media playing without a gesture and third-party cookies have been this app's behaviour since its first build, and
     * nothing in this file depends on either being off.
     *
     * ⚠️ initialize() ON A BACKGROUND THREAD (Google's guidance — it does disk and network work, an ANR risk on the main
     * thread), registerWebView ON THE MAIN THREAD, which Google requires; it does not wait for initialize. The AdMob app id
     * is checked at BUILD time (app/build.gradle admobAppId), because the SDK's init provider reads it before this activity
     * exists and throws at process start on a bad one — a runtime check here could never run.
     *
     * ⚠️ NON-PERSONALISED is the site's doing, not this method's: it forces Advertising consent off in the apps
     * (src/lib/consent.ts isNativeContext), so the AdSense tag asks with requestNonPersonalizedAds = 1. The SDK still merges
     * com.google.android.gms.permission.AD_ID into the manifest (play-services-ads-identifier): Play Console's
     * "Advertising ID" declaration has to say the app uses it, for advertising.
     */
    private void installAds(WebView webView) {
        CookieManager.getInstance().setAcceptThirdPartyCookies(webView, true);
        final WebSettings settings = webView.getSettings();
        settings.setJavaScriptEnabled(true);
        settings.setDomStorageEnabled(true);
        settings.setMediaPlaybackRequiresUserGesture(false);
        final Context app = getApplicationContext();
        new Thread(() -> MobileAds.initialize(app), "eno-ads-init").start();
        MobileAds.registerWebView(webView);
    }

    @Override
    public void onCreate(Bundle savedInstanceState) {
        // Applies postSplashScreenTheme once the splash is done (installSplashScreen is what swaps
        // the theme — without it the activity would keep the launch theme). Must run before
        // super.onCreate.
        SplashScreen.installSplashScreen(this);
        // Local plugins must be registered BEFORE super.onCreate, which builds the bridge (Capacitor docs).
        registerPlugin(EnoHapticsPlugin.class);
        super.onCreate(savedInstanceState);
        // Capacitor 9 (2026-12-20): SystemBars needs edge-to-edge on EVERY Android version, in 'css' insets mode too
        // (capacitor.config.ts); Android 15+ enforced it already. Here, after super.onCreate, as the Capacitor 9 guide places it
        // (`cap migrate` had pasted it into the javadoc above, where it never ran).
        EdgeToEdge.enable(this);
        // Everything from here on is a WARM event (see the field comment).
        started = true;

        final WebView webView = getBridge().getWebView();
        // Registered in the SAME main-thread turn as super.onCreate's loadUrl — the remote
        // document's JS context cannot have been created yet (no network response has landed),
        // so the injection applies to the initial page load, not just the next one. If a device
        // ever races this anyway, the web side optional-chains and PTR falls back to the
        // scrollY-only gate (fail-open).
        webView.addJavascriptInterface(new EnoNativeBridge(), "EnoNative");
        // The website's AdSense slots (1.0.6): this web view, and only this one, is registered with Google. Same turn as
        // the line above, for the same reason — the first document must already see it. See installAds.
        installAds(webView);

        // server.errorPath (error.html — the branded "You're offline" page) must fire ONLY on a real
        // network failure. Capacitor's BridgeWebViewClient also swaps it in from onReceivedHttpError,
        // i.e. on ANY main-frame HTTP status >= 400 — so a removed listing (a perfectly good branded
        // 404 page served by Next.js) told the user they had no internet. iOS never had this bug:
        // WKWebView renders 4xx/5xx bodies and only calls didFail for transport errors, so this
        // restores parity. onReceivedError (ERR_INTERNET_DISCONNECTED / DNS / timeout / refused) is
        // left inherited — that IS the genuine offline signal, and the error page still shows there.
        // The override is deliberately empty: android.webkit.WebViewClient.onReceivedHttpError is a
        // no-op stub, and Java has no super.super to reach past BridgeWebViewClient's loadUrl. The
        // only thing dropped is Capacitor's WebViewListener fan-out for this one event; no plugin in
        // this app registers a WebViewListener. Swapped in the same main-thread turn as the initial
        // load, so it is the client that sees the first response (callbacks are posted to the main
        // looper and cannot run before onCreate yields).
        getBridge().setWebViewClient(new BridgeWebViewClient(getBridge()) {
            @Override
            public void onReceivedHttpError(WebView view, WebResourceRequest request, WebResourceResponse errorResponse) {
                // Intentionally no super call — leave the server's own 404/500 page on screen.
            }

            // The next three overrides only OBSERVE which origin the WebView is heading for, so
            // onNewIntent can tell whether the page that is about to be on screen can route a deep
            // link itself. Every one of them delegates to super unchanged.
            @Override
            public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
                boolean openedExternally = super.shouldOverrideUrlLoading(view, request);
                if (!openedExternally && request.isForMainFrame()) {
                    pendingUrl = request.getUrl().toString();
                }
                return openedExternally;
            }

            @Override
            public void onPageStarted(WebView view, String url, Bitmap favicon) {
                pendingUrl = url;
                super.onPageStarted(view, url, favicon);
            }

            @Override
            public void onPageFinished(WebView view, String url) {
                pendingUrl = null;
                super.onPageFinished(view, url);
            }

            @Override
            public void onReceivedError(WebView view, WebResourceRequest request, WebResourceError error) {
                // A failed main-frame load produces no onPageFinished on every device — clear the
                // in-flight marker here too. super still swaps in server.errorPath (see above).
                if (request.isForMainFrame()) pendingUrl = null;
                super.onReceivedError(view, request, error);
            }
        });

        final ViewGroup parent = (ViewGroup) webView.getParent();
        if (parent == null) return;

        final int index = parent.indexOfChild(webView);
        final ViewGroup.LayoutParams originalParams = webView.getLayoutParams();
        parent.removeView(webView);

        swipeRefresh = new SidewaysAwareRefreshLayout(this);
        swipeRefresh.setLayoutParams(originalParams);
        /*
         * ⚠️ THE SPINNER WAS THE PLATFORM DEFAULT — a grey arc on a white puck, in an app whose
         * every other control is brand blue, and unreadable on the dark theme because the puck
         * never changed with it. Owner, 2026-09-06: the pull-down should have "a pleasant
         * animation thats relevant". Brand arc, themed puck; both resolve per night/day from the
         * res values and values-night colors.xml, which is also where the canvas colour behind
         * this control lives.
         */
        applyRefreshColors();
        /*
         * ⛔ THE PUCK SETTLES BELOW THE APP HEADER, AND EVERY NUMBER HERE COMES FROM THE LIBRARY
         * SOURCE RATHER THAN FROM GUESSING AT IT. Two earlier versions were wrong in two ways:
         *
         * 1. setProgressViewOffset(false, 8dp, 72dp) moved the START offset. SwipeRefreshLayout.java
         *    :437 defaults it to `-mCircleDiameter` — above the top edge, hidden. A positive start
         *    parks a full-size puck permanently visible inside the header, and with scale=false it
         *    never fades. Only the REST position may move, so this uses setProgressViewEndTarget and
         *    leaves `mUsingCustomStart` false.
         * 2. `end` IS NOT THE PUCK'S TOP. With mUsingCustomStart false, :490 computes
         *    `endTarget = mSpinnerOffsetEnd + mOriginalOffsetTop`, and mOriginalOffsetTop is that
         *    negative diameter — so the circle comes to rest with its top at `end - 40dp`
         *    (CIRCLE_DIAMETER, :88, times density). Passing the header height alone therefore left
         *    the puck 40dp INSIDE the header. The diameter has to be added back.
         *
         * ⚠️ AND THE HEADER IS MEASURED, NOT A CONSTANT, because the WebView runs edge-to-edge under
         * the status bar: #app-header is a 64dp bar PLUS `padding-top: safe-area-inset-top`
         * (globals.css `html.native #app-header`). Rest target = inset + 64dp header + 16dp of air
         * + 40dp circle.
         *
         * ⛔ READ THE INSET, DO NOT INTERCEPT IT. An earlier version installed
         * setOnApplyWindowInsetsListener on this ViewGroup and returned the insets — which REPLACES
         * the group's own onApplyWindowInsets and stops the dispatch reaching the WebView, so
         * env(safe-area-inset-top) would have collapsed to 0 and the app header would have slid
         * under the notch. Reading the root insets after layout touches nothing.
         */
        /*
         * ⛔ NO WINDOW-INSETS LISTENER HERE, AND THAT IS THE POINT. Two earlier versions installed
         * one on this ViewGroup. Setting a listener REPLACES a view's onApplyWindowInsets, and for
         * a ViewGroup that method is what forwards insets to children — so the first version left
         * the WebView with no insets at all, collapsing env(safe-area-inset-top) and sliding
         * #app-header under the notch. The second forwarded them by hand, which works but had three
         * reviewers arguing about whether it also double-dispatches. A puck's rest position is not
         * worth being anywhere near that machinery: the platform's own status_bar_height resource
         * gives the same number, is available before the first traversal rather than null during
         * it, and touches no dispatch chain whatsoever.
         * ⚠️ RE-APPLIED ON CONFIGURATION CHANGE so rotation and a theme switch keep it right; see
         * onConfigurationChanged below.
         */
        /*
         * ⛔ APPLIED NOW *AND* AGAIN AFTER ATTACH, BECAUSE ONLY THE SECOND ONE CAN SEE THE INSETS.
         * At this point the view is not attached to the window, so getRootWindowInsets is null and
         * topInsetPx() returns its status_bar_height fallback — which knows nothing about a display
         * cutout. Three reviewers pointed out that nothing then corrected it until a configuration
         * change, so on a hole-punch phone the puck stayed stranded inside the header for the whole
         * session. The immediate call keeps the first frame sane; the attach callback replaces it
         * with the real number.
         */
        applyRefreshEndTarget();
        /*
         * ⛔ ON EVERY LAYOUT, NOT ON A post() — post() ONLY PROMISES "NEXT FRAME", NOT "AFTER THE
         * INSETS ARRIVED". Two reviewers pointed out the race in both directions: a cold launch
         * whose runnable beats the first traversal keeps the cutout-blind fallback for the whole
         * session, and a rotation whose runnable beats the new dispatch reads the PREVIOUS
         * orientation's inset. A layout pass, by contrast, happens after insets are applied — every
         * time, on attach, on rotation, and when the system bars change — so reading them here is
         * ordered by construction rather than by hope. It is still only a READ: no listener is
         * installed on the inset dispatch chain, which is what broke env(safe-area-inset-top) in an
         * earlier version of this block.
         * ⚠️ GUARDED ON A CHANGE, because setProgressViewEndTarget invalidates the circle and an
         * unconditional call from a layout listener is a layout loop.
         * ⚠️ KNOWN GAP, STATED RATHER THAN PAPERED OVER: an inset change that lays nothing out —
         * system bars appearing or disappearing in an immersive window whose bounds do not move —
         * would not fire this. The app never enters immersive mode, so the case is unreachable
         * today; if it ever does, the answer is an insets listener that FORWARDS (see the note
         * above about what happens when one does not), not a poll.
         */
        swipeRefresh.addOnLayoutChangeListener((v, l, t, r, b, ol, ot, or_, ob) -> applyRefreshEndTarget());
        swipeRefresh.addView(webView, new ViewGroup.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        parent.addView(swipeRefresh, index);

        swipeRefresh.setOnRefreshListener(() -> {
            final int generation = ++refreshGeneration;
            // Tag the pull with its generation so the web can echo it back through
            // EnoNative.refreshDone() and we only ever retract the spinner for THIS pull.
            webView.evaluateJavascript(
                    "window.dispatchEvent(new CustomEvent('eno:native-refresh',{detail:{gen:" + generation + "}}))",
                    null);
            // Safety CEILING only. The spinner is normally retracted by the web's refreshDone() the
            // instant router.refresh() settles; this just guarantees it can never stick if that call
            // never arrives (an older web bundle, a failed refetch, offline). Generous so a genuinely
            // slow refresh isn't cut short.
            webView.postDelayed(() -> endRefresh(generation), 12000);
        });
        // Block the pull whenever the page disabled it, or the WebView isn't at the very top —
        // otherwise a normal scroll-up (or a drag on an inner scroller) would trigger it.
        swipeRefresh.setOnChildScrollUpCallback((parent1, child) -> !ptrEnabled || webView.getScrollY() > 0);
    }

    /**
     * Deep links while the document on screen may not be the app's origin.
     *
     * launchMode is singleTask, so a link that arrives at an already-running app lands here.
     * Capacitor's own handling (BridgeActivity -> AppPlugin.handleOnNewIntent) fires the JS
     * `appUrlOpen` event — but Android injects Capacitor ONLY into the server origin
     * (https://eno.vn), so while the WebView is showing the local offline page there is no
     * listener at all. The event is then RETAINED natively (notifyListeners(...,
     * retainUntilConsumed = true)) and replayed whenever eno.vn next registers a listener: the tap
     * does nothing now, and teleports the user somewhere unexpected later.
     *
     * So: when the document on screen cannot route the link itself, navigate the WebView here, and
     * hand super a data-stripped COPY of the intent. AppPlugin.handleOnNewIntent bails when
     * getData() is null, so the same link cannot ALSO be queued and replayed — while every other
     * plugin still sees the intent (a push tap is identified by the "google.message_id" EXTRA, not
     * by the data URI, so PushNotifications is unaffected). ⚠️ setData(null) also clears the MIME
     * type: harmless for an ACTION_VIEW deep link, which carries none, but check that again before
     * adding a plugin that reads intent.getType(). setIntent() is deliberately NOT called:
     * getIntent() must keep returning the LAUNCH intent, or an OS-killed app restored from Recents
     * would replay this warm link as a cold-start one.
     */
    @Override
    protected void onNewIntent(Intent intent) {
        if (started && intent != null && Intent.ACTION_VIEW.equals(intent.getAction())) {
            String target = resolveFirstPartyTarget(intent.getData(), 0);
            WebView webView = getBridge() != null ? getBridge().getWebView() : null;
            if (target != null && webView != null && !webCanRouteDeepLink()) {
                webView.loadUrl(target);
                Intent stripped = new Intent(intent);
                stripped.setData(null);
                super.onNewIntent(stripped);
                return;
            }
        }
        super.onNewIntent(intent);
    }

    /**
     * True when the document in the WebView handles appUrlOpen itself. Requires the COMMITTED page
     * AND any navigation still in flight to be eno.vn — the only origin Capacitor is injected into
     * on Android, and the one whose routeDeepLink handles every link shape in-SPA (a native
     * loadUrl would downgrade that to a full page fetch).
     *
     * The AND is what makes pendingUrl safe to consult. A navigation can start and never produce
     * onPageFinished (cancelled, 204, download, SSL block), so pendingUrl CAN go stale — and with
     * an "either" test a stale eno.vn value stuck on the offline page would silently re-open the
     * very bug this fixes. Requiring both means every stale combination fails toward "navigate it
     * natively": the link always works, at worst with a redundant full load.
     */
    private boolean webCanRouteDeepLink() {
        if (getBridge() == null || getBridge().getWebView() == null) return false;
        if (!isMarketUrl(getBridge().getWebView().getUrl())) return false;
        String pending = pendingUrl;
        return pending == null || isMarketUrl(pending);
    }

    private static boolean isMarketUrl(String value) {
        if (value == null) return false;
        Uri uri = Uri.parse(value);
        String host = uri.getHost();
        if (host == null || !"https".equalsIgnoreCase(uri.getScheme())) return false;
        return MARKET_HOSTS.contains(host.toLowerCase(Locale.ROOT));
    }

    /**
     * Resolve an incoming link to a first-party https URL, or null to leave it to Capacitor.
     * Mirrors the web contract (src/lib/deep-link.ts canonicalAppPath + native-bootstrap's
     * routeDeepLink): canonicalize, then validate. Anything unrecognised — notably
     * enovn://auth-callback, whose PKCE exchange must finish in the JS that started it — returns
     * null and travels the untouched Capacitor path.
     */
    private static String resolveFirstPartyTarget(Uri uri, int depth) {
        if (uri == null || depth > 1 || uri.getScheme() == null) return null;
        // Parser-differential defence, applied to the WHOLE link before anything is trusted.
        // Chromium (the WebView's own URL parser) treats a raw `\` as an authority terminator and
        // strips raw tab/CR/LF anywhere in a URL; android.net.Uri does neither on every platform
        // build we ship to. So `https://evil.example\@eno.vn/` can read as host "eno.vn" HERE and
        // load evil.example THERE. Refuse the characters outright instead of chasing the
        // difference — no real deep link contains them (canonicalAppPath rejects them too).
        if (hasParserSplitChars(uri.toString())) return null;
        String scheme = uri.getScheme().toLowerCase(Locale.ROOT);

        if ("https".equals(scheme)) {
            // No userinfo, EVER — the other half of the same escape, and no legitimate eno deep
            // link carries credentials.
            String authority = uri.getEncodedAuthority();
            if (authority == null || authority.indexOf('@') >= 0) return null;
            // An explicit port is a DIFFERENT origin than the one we trust; no eno link has one.
            if (uri.getPort() != -1) return null;
            String host = uri.getHost();
            if (host == null || !FIRST_PARTY_HOSTS.contains(host.toLowerCase(Locale.ROOT))) return null;
            if (!isRoutablePath(uri.getPath())) return null;
            return uri.toString();
        }

        if (!"enovn".equals(scheme) || !"open".equals(uri.getHost())) return null;
        String absolute = queryParameter(uri, "url");
        if (absolute != null) {
            // https only — forbids enovn-in-enovn nesting (unbounded recursion).
            if (!absolute.startsWith("https://")) return null;
            return resolveFirstPartyTarget(Uri.parse(absolute), depth + 1);
        }
        return marketUrlForPath(queryParameter(uri, "path"));
    }

    /** Characters the WebView's parser re-reads or strips, and android.net.Uri may not. */
    private static boolean hasParserSplitChars(String value) {
        return value.indexOf('\\') >= 0 || value.indexOf('\t') >= 0
                || value.indexOf('\n') >= 0 || value.indexOf('\r') >= 0;
    }

    /** getQueryParameter throws on a non-hierarchical (opaque) Uri; treat that as "absent". */
    private static String queryParameter(Uri uri, String name) {
        try {
            return uri.isHierarchical() ? uri.getQueryParameter(name) : null;
        } catch (UnsupportedOperationException e) {
            return null;
        }
    }

    private static String marketUrlForPath(String raw) {
        // `//evil.example` and `/\evil.example` are protocol-relative escapes: appended to an origin
        // they resolve to a FOREIGN host. Reject rather than try to normalise.
        if (raw == null || !raw.startsWith("/") || raw.startsWith("//") || raw.startsWith("/\\")) return null;
        // ⚠️ getQueryParameter DECODED this once, so a `%09` written in the link is a RAW TAB here —
        // invisible to the top-level hasParserSplitChars, which only saw the encoded form. Chromium
        // strips TAB/CR/LF before parsing, so `?path=%2F%09auth%2Fcallback` would sail past the
        // /auth prefix check and then load /auth/callback. Re-check the decoded value.
        if (hasParserSplitChars(raw)) return null;
        int cut = raw.length();
        for (int i = 0; i < raw.length(); i++) {
            char c = raw.charAt(i);
            if (c == '?' || c == '#') { cut = i; break; }
        }
        if (!isRoutablePath(raw.substring(0, cut))) return null;
        String joined = MARKET_ORIGIN + raw;
        // Belt and braces: whatever that string parses to, it must still be the marketplace origin.
        Uri parsed = Uri.parse(joined);
        String host = parsed.getHost();
        if (!"https".equalsIgnoreCase(parsed.getScheme()) || host == null
                || !MARKET_HOSTS.contains(host.toLowerCase(Locale.ROOT))) return null;
        return joined;
    }

    /**
     * Decode to a bounded fixpoint so double-encoded input can't slip past the prefix checks, and check
     * EVERY spelling on the way: refuse backslash smuggling, dot-segment traversal, framework paths and
     * the auth routes (mirrors canonicalAppPath in src/lib/deep-link.ts — a crafted link must never drive
     * sign-in/OAuth). Still changing after the last round = no stable spelling = refused.
     * ⚠️ A PATH MEETS TWO DECODERS BEFORE CAPACITOR SEES IT, and must settle routable under BOTH: the WebView's
     * own URL parser (Chromium unescapes what it can and leaves a broken `%` alone — decodedLeniently), then
     * Uri.getPath() (Uri.decode, which swallows the character after a broken `%`). `/%5%46…` and `/%%35F…`
     * read harmless to Uri.decode alone, yet Chromium turns them into `/%5F…`, which getPath() reads as `/_`.
     * (URLDecoder, used here before, threw on any malformed escape and the old loop then checked the
     * still-encoded string.)
     */
    private static boolean isRoutablePath(String rawPath) {
        if (rawPath == null) return false;
        return settlesRoutable(rawPath, true) && settlesRoutable(rawPath, false);
    }

    /** One decoder's chain: every spelling checked, until it stops changing (true) — refused, or never settling, is false. */
    private static boolean settlesRoutable(String rawPath, boolean chromium) {
        String probe = rawPath;
        for (int i = 0; i < 5; i++) {
            if (!isRoutableSpelling(probe)) return false;
            String decoded = chromium ? decodedLeniently(probe) : Uri.decode(probe);
            if (decoded.equals(probe)) return true;
            probe = decoded;
        }
        return false;
    }

    /**
     * %-decoding the way Chromium reads a URL: every escape that decodes is decoded, a malformed `%` stays as
     * written and takes nothing with it; a broken UTF-8 sequence becomes U+FFFD. The same rules as iOS's
     * decodedLeniently and src/lib/deep-link.ts decodeLeniently.
     */
    private static String decodedLeniently(String value) {
        byte[] source = value.getBytes(StandardCharsets.UTF_8);
        ByteArrayOutputStream bytes = new ByteArrayOutputStream(source.length);
        for (int i = 0; i < source.length; i++) {
            int high = source[i] == '%' && i + 2 < source.length ? hexDigit(source[i + 1]) : -1;
            int low = high >= 0 ? hexDigit(source[i + 2]) : -1;
            if (low >= 0) {
                bytes.write(high << 4 | low);
                i += 2;
            } else {
                bytes.write(source[i]);
            }
        }
        return new String(bytes.toByteArray(), StandardCharsets.UTF_8);
    }

    private static int hexDigit(byte c) {
        if (c >= '0' && c <= '9') return c - '0';
        if (c >= 'a' && c <= 'f') return c - 'a' + 10;
        if (c >= 'A' && c <= 'F') return c - 'A' + 10;
        return -1;
    }

    private static boolean isRoutableSpelling(String spelling) {
        // Same reason as marketUrlForPath: after decoding, a smuggled `%5C`/`%09` is a live
        // parser-splitting character again.
        if (hasParserSplitChars(spelling)) return false;
        // `/a/../auth` reaches /auth once the network stack normalises it, but sails past a
        // startsWith test — the JS side never had this hole because `new URL()` normalises dot
        // segments before it checks, while Uri.getPath() does not. Nothing legitimate here has a
        // `.` or `..` segment, so refuse them rather than normalise a string we then load
        // un-normalised.
        for (String segment : spelling.split("/", -1)) {
            if (".".equals(segment) || "..".equals(segment)) return false;
        }
        String lower = spelling.toLowerCase(Locale.ROOT);
        // ⛔ "/_" is framework territory: Capacitor ≤8.4.2 answers /_capacitor_http_interceptor_ on the app's
        // own origin by fetching any URL it is handed (GHSA-rvm3-566m-v7fv). 8.4.3 refuses that navigation
        // itself; this keeps every link shape away from it anyway. "//" would leave the origin once appended.
        if (lower.startsWith("/_") || lower.startsWith("//")) return false;
        return !(lower.startsWith("/auth") || lower.startsWith("/signin"));
    }

    /**
     * The top safe inset in px: the real one where it can be READ, the platform resource where it
     * cannot.
     *
     * ⛔ THIS READS INSETS, IT NEVER INSTALLS A LISTENER. Two earlier versions did, and setting a
     * listener REPLACES a ViewGroup's onApplyWindowInsets — which is the method that forwards
     * insets to children — so the WebView lost env(safe-area-inset-top) and #app-header slid under
     * the notch. Reading getRootWindowInsets touches no dispatch chain at all.
     *
     * ⚠️ AND IT ASKS FOR statusBars() | displayCutout(), because those are what
     * env(safe-area-inset-top) resolves to in the WebView, and the puck must clear the header the
     * WebView actually draws. On a hole-punch phone the cutout can exceed the status bar; in
     * landscape the status bar can collapse while the cutout does not. The `status_bar_height`
     * resource knows about neither, so it is only the fallback for the first frame, before the
     * window has been attached and there is nothing to read.
     */
    private int topInsetPx() {
        final View decor = getWindow() != null ? getWindow().getDecorView() : null;
        if (decor != null) {
            final WindowInsetsCompat insets = ViewCompat.getRootWindowInsets(decor);
            if (insets != null) {
                return insets.getInsets(WindowInsetsCompat.Type.statusBars()
                        | WindowInsetsCompat.Type.displayCutout()).top;
            }
        }
        final int id = getResources().getIdentifier("status_bar_height", "dimen", "android");
        return id > 0 ? getResources().getDimensionPixelSize(id) : 0;
    }

    /**
     * Where the refresh puck comes to rest. `end` is NOT the puck's top: with the default (hidden)
     * start offset, SwipeRefreshLayout:490 computes `endTarget = mSpinnerOffsetEnd + mOriginalOffsetTop`
     * and mOriginalOffsetTop is -CIRCLE_DIAMETER, so the circle's top lands at `end - 40dp`. Hence
     * inset + 64dp header + 16dp of air + the 40dp diameter that gets subtracted straight back off.
     */
    private int refreshEndTargetPx = -1;

    private void applyRefreshEndTarget() {
        if (swipeRefresh == null) return;
        final float density = getResources().getDisplayMetrics().density;
        final int target = topInsetPx() + (int) ((64 + 16 + 40) * density);
        if (target == refreshEndTargetPx) return;   // see the layout-loop note at the call site
        refreshEndTargetPx = target;
        swipeRefresh.setProgressViewEndTarget(false, target);
    }

    /**
     * ⛔ RESOLVED FROM RESOURCES EVERY TIME, NEVER CACHED — A LIVE THEME SWITCH LEAVES THEM STALE
     * OTHERWISE, AND THAT REPRODUCES THE EXACT BUG THIS CHANGE WAS MADE TO FIX. AndroidManifest
     * declares `uiMode` in configChanges (Capacitor's template does), so switching the system theme
     * while the app is alive does NOT recreate the activity. The WebView repaints through
     * prefers-color-scheme, but anything resolved once in onCreate keeps the old theme's value —
     * so the page would go dark while the puck and the window canvas behind the overscroll stayed
     * light, which is the wrong-colour band the owner reported in the first place. All four
     * reviewers found this; nothing in the gates could have.
     */
    private void applyRefreshColors() {
        if (swipeRefresh == null) return;
        final boolean dark = appIsDark();
        swipeRefresh.setColorSchemeColors(ContextCompat.getColor(
                this, dark ? R.color.refreshSpinnerDark : R.color.refreshSpinnerLight));
        // The puck stays white in both themes on purpose — see values/colors.xml.
        swipeRefresh.setProgressBackgroundColorSchemeColor(
                ContextCompat.getColor(this, R.color.refreshSpinnerBg));
        getWindow().setBackgroundDrawable(new android.graphics.drawable.ColorDrawable(
                ContextCompat.getColor(this, dark ? R.color.cardDark : R.color.cardLight)));
    }

    /**
     * ⛔ THE APP'S OWN THEME, NOT ANDROID'S NIGHT MODE — AND THE BRIDGE FOR IT ALREADY EXISTED.
     * Every native colour here used to resolve through values/ vs values-night/, so a user who
     * explicitly picked Light in-app on a Dark phone got dark native chrome behind a light page:
     * the wrong-colour overscroll band the owner reported, for exactly the people who had opted out
     * of the system theme. Four reviewers raised it across three rounds and each time the answer
     * was "that needs a theme bridge, which is its own change". It is not: `theme-context.tsx:81`
     * has been mirroring the RESOLVED scheme into Capacitor Preferences as `eno-resolved-theme`
     * since Phase 2 M1, and Capacitor's Android Preferences plugin stores that in the
     * `CapacitorStorage` SharedPreferences group (PreferencesConfiguration.java:9). Reading it is
     * six lines and it makes the native canvas follow the same choice the page does.
     *
     * ⚠️ THE FALLBACK IS ANDROID'S NIGHT MODE, which is right for the two cases with no answer yet:
     * a first launch before the web app has ever resolved a theme, and a user who never overrode it
     * (the mirror then holds the same value anyway).
     */
    private boolean appIsDark() {
        final String mirrored = getSharedPreferences("CapacitorStorage", MODE_PRIVATE)
                .getString("eno-resolved-theme", null);
        if ("dark".equals(mirrored)) return true;
        if ("light".equals(mirrored)) return false;
        return (getResources().getConfiguration().uiMode
                & android.content.res.Configuration.UI_MODE_NIGHT_MASK)
                == android.content.res.Configuration.UI_MODE_NIGHT_YES;
    }

    /**
     * ⛔ HELD AS A FIELD ON PURPOSE: SharedPreferences keeps only a WEAK reference to its listeners,
     * so a lambda passed inline is collected at the next GC and the theme silently stops following.
     */
    private final android.content.SharedPreferences.OnSharedPreferenceChangeListener themeMirrorListener =
            (prefs, key) -> {
                if ("eno-resolved-theme".equals(key)) runOnUiThread(this::applyRefreshColors);
            };

    /**
     * ⛔ OBSERVE THE MIRROR, DO NOT ONLY SAMPLE IT AT LIFECYCLE POINTS. Reading `eno-resolved-theme`
     * in onResume and onConfigurationChanged covered a system switch and a trip through the
     * background, and three reviewers pointed out the case those two miss entirely: eno.vn is a
     * single-page app, so a user changing the theme in its own settings never pauses this activity
     * and never changes its configuration. The native canvas and spinner would have stayed on the
     * old theme until something unrelated happened — which is the same wrong-colour band, reached
     * by the one route a user is most likely to take deliberately.
     * Capacitor's Preferences plugin writes through SharedPreferences.Editor, so this fires on the
     * web app's own write with no bridge, no polling and no new plumbing.
     */
    @Override
    public void onResume() {
        super.onResume();
        getSharedPreferences("CapacitorStorage", MODE_PRIVATE)
                .registerOnSharedPreferenceChangeListener(themeMirrorListener);
        /*
         * ⚠️ RE-READ ON RESUME. The mirror is written by the web app whenever its resolved theme
         * changes, and nothing notifies native when that happens — a user toggling the theme in
         * app settings would otherwise keep the old canvas until the next configuration change.
         * Resume covers the realistic paths (settings screen, backgrounding, system switch) and is
         * cheap: applyRefreshColors only touches two setters and a window drawable.
         */
        applyRefreshColors();
    }

    @Override
    public void onPause() {
        super.onPause();
        getSharedPreferences("CapacitorStorage", MODE_PRIVATE)
                .unregisterOnSharedPreferenceChangeListener(themeMirrorListener);
    }

    @Override
    public void onConfigurationChanged(android.content.res.Configuration newConfig) {
        super.onConfigurationChanged(newConfig);
        /*
         * Rotation changes the top inset; a rest position computed once at startup would strand the
         * puck inside the header in the other orientation.
         * ⚠️ POSTED, NOT IMMEDIATE. onConfigurationChanged runs BEFORE the window manager dispatches
         * the new insets, so reading them here would produce the previous orientation's number —
         * the same staleness this call exists to remove, one frame later.
         */
        // The layout listener installed in setup already re-reads the insets on the post-rotation
        // pass; this only makes sure a configuration change that somehow lays nothing out is still
        // reflected. Cheap, and idempotent thanks to the equality guard.
        if (swipeRefresh != null) swipeRefresh.post(this::applyRefreshEndTarget);
        // ⚠️ AND THE COLOURS, for the uiMode case above. `getResources()` has already been updated
        // with the new configuration by the time this runs, so re-resolving is all that is needed.
        // applyRefreshColors repaints the window too: styles.xml's android:windowBackground is
        // resolved by the framework when the theme is applied and does not follow a live change.
        applyRefreshColors();
    }
}
