package io.github.tanox9090.rustnav;

import android.Manifest;
import android.app.Activity;
import android.app.ActivityManager;
import android.app.AlertDialog;
import android.app.DownloadManager;
import android.content.ActivityNotFoundException;
import android.content.ClipData;
import android.content.ComponentCallbacks2;
import android.content.ContentValues;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.PackageManager;
import android.graphics.Bitmap;
import android.graphics.Color;
import android.media.AudioManager;
import android.net.Uri;
import android.net.http.SslError;
import android.os.Build;
import android.os.Bundle;
import android.os.Environment;
import android.os.Handler;
import android.os.Looper;
import android.os.Message;
import android.os.SystemClock;
import android.provider.MediaStore;
import android.text.InputType;
import android.util.Base64;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.Menu;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputMethodManager;
import android.webkit.CookieManager;
import android.webkit.GeolocationPermissions;
import android.webkit.MimeTypeMap;
import android.webkit.PermissionRequest;
import android.webkit.RenderProcessGoneDetail;
import android.webkit.SslErrorHandler;
import android.webkit.URLUtil;
import android.webkit.ValueCallback;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceRequest;
import android.webkit.WebSettings;
import android.webkit.WebStorage;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.PopupMenu;
import android.widget.ProgressBar;
import android.widget.TextView;
import android.widget.Toast;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;
import org.json.JSONTokener;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.OutputStream;
import java.net.URLDecoder;
import java.util.ArrayList;
import java.util.Collections;
import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import java.util.Set;
import java.util.function.Consumer;

public class MainActivity extends Activity {
  private static final String HOME = "file:///android_asset/home.html";
  private static final String RELEASES = "https://github.com/Tanox9090v2/RustNav/releases/latest";
  private static final String[] ENGINES = {"duckduckgo", "google", "bing", "brave", "qwant"};
  private static final String[] SEARCH = {
      "https://duckduckgo.com/?q=", "https://www.google.com/search?q=", "https://www.bing.com/search?q=",
      "https://search.brave.com/search?q=", "https://www.qwant.com/?q="};
  private static final int PICK_FILE = 1;
  private static final int ASK_PERMISSION = 2;

  /** Au-delà de ce délai sans être affiché, un onglet est mis en veille. */
  private static final long IDLE_MS = 15 * 60 * 1000;
  private static final long SWEEP_MS = 5 * 60 * 1000;

  /**
   * Vrai si la page ne doit pas être libérée : média en lecture, saisie en cours ou page qui
   * demande confirmation avant d'être quittée.
   */
  private static final String BUSY_JS =
      "(function(){try{"
          + "if(window.onbeforeunload)return true;"
          + "function busy(d){"
          + "if([].some.call(d.querySelectorAll('audio,video'),function(m){return !m.paused&&!m.ended}))return true;"
          + "var a=d.activeElement;if(a&&a.isContentEditable&&a.textContent.trim())return true;"
          + "if([].some.call(d.querySelectorAll('input,textarea'),function(e){var t=e.type;"
          + "if(t==='hidden'||t==='submit'||t==='button'||t==='reset'||t==='image')return false;"
          + "if(t==='checkbox'||t==='radio')return e.checked!==e.defaultChecked;"
          + "return e.value!==e.defaultValue}))return true;"
          + "if([].some.call(d.querySelectorAll('select'),function(s){var o=[].slice.call(s.options);"
          + "return o.some(function(x){return x.defaultSelected})"
          + "?o.some(function(x){return x.selected!==x.defaultSelected}):s.selectedIndex>0}))return true;"
          + "return [].some.call(d.querySelectorAll('iframe'),function(f){"
          + "try{return f.contentDocument?busy(f.contentDocument):false}catch(e){return false}})}"
          + "return busy(document)}catch(e){return true}})()";

  /** Un onglet : sa vue web n'existe que tant qu'il est affiché ou récemment utilisé. */
  private static final class Tab {
    WebView web;
    String url = HOME;
    String title = "";
    Bundle state;
    boolean desktop;
    boolean popup;
    /** Fenêtre ouverte par script et encore reliée à son ouvreur (connexion OAuth, paiement). */
    boolean linked;
    Tab opener;
    long used;
    long crashed;
  }

  private final List<Tab> tabs = new ArrayList<>();
  private final Handler handler = new Handler(Looper.getMainLooper());
  private final Runnable sweep = new Runnable() {
    @Override
    public void run() {
      suspendHidden(IDLE_MS);
      handler.postDelayed(this, SWEEP_MS);
    }
  };
  /** Sites autorisés à connaître la position, pour cette session seulement. */
  private final Set<String> located = new HashSet<>();
  private int current;
  private int maxLive = 5;
  private SharedPreferences prefs;
  private FrameLayout stage;
  private EditText address;
  private TextView tabButton;
  private ProgressBar progress;
  private View fullscreen;
  private WebChromeClient.CustomViewCallback fullscreenDone;
  private ValueCallback<Uri[]> fileDone;
  private AlertDialog permissionDialog;
  private Consumer<Boolean> permissionDone;
  private boolean permissionAny;

  @Override
  protected void onCreate(Bundle state) {
    super.onCreate(state);
    prefs = getSharedPreferences("rustnav", MODE_PRIVATE);
    if (((ActivityManager) getSystemService(Context.ACTIVITY_SERVICE)).isLowRamDevice()) maxLive = 2;
    buildUi();
    Intent intent = getIntent();
    // Après une recréation ou un retour depuis les applications récentes, le lien a déjà été ouvert.
    String link = state == null && intent != null
        && (intent.getFlags() & Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) == 0 ? webLink(intent) : null;
    int saved = prefs.getInt("current", 0);
    JSONArray session = list("session");
    JSONArray titles = list("titles");
    for (int i = 0; i < session.length(); i++) {
      Tab t = new Tab();
      t.url = session.optString(i, HOME);
      t.title = titles.optString(i, "");
      tabs.add(t);
    }
    if (link != null) newTab(link);
    else if (tabs.isEmpty()) newTab(HOME);
    else show(Math.max(0, Math.min(saved, tabs.size() - 1)));
    handler.postDelayed(sweep, SWEEP_MS);
  }

  private static String webLink(Intent intent) {
    Uri data = intent.getData();
    if (data == null) return null;
    String link = data.normalizeScheme().toString();
    return isWeb(link) ? link : null;
  }

  @Override
  protected void onNewIntent(Intent intent) {
    super.onNewIntent(intent);
    String link = webLink(intent);
    if (link != null) {
      leaveFullscreen();
      newTab(link);
    }
  }

  @Override
  protected void onPause() {
    super.onPause();
    saveSession();
    CookieManager.getInstance().flush();
  }

  @Override
  protected void onDestroy() {
    handler.removeCallbacksAndMessages(null);
    leaveFullscreen();
    stage.removeAllViews();
    for (Tab t : tabs) {
      if (t.web != null) t.web.destroy();
      t.web = null;
    }
    super.onDestroy();
  }

  @Override
  public void onTrimMemory(int level) {
    super.onTrimMemory(level);
    // UI_HIDDEN signale seulement que l'application passe en arrière-plan.
    if (level >= ComponentCallbacks2.TRIM_MEMORY_RUNNING_LOW && level != ComponentCallbacks2.TRIM_MEMORY_UI_HIDDEN) {
      suspendHidden(0);
    }
  }

  @Override
  public void onLowMemory() {
    super.onLowMemory();
    suspendHidden(0);
  }

  /** Onglets ouverts, pour les retrouver au prochain lancement (même après un arrêt forcé). */
  private void saveSession() {
    JSONArray urls = new JSONArray();
    JSONArray titles = new JSONArray();
    for (Tab t : tabs) {
      boolean keep = !t.url.startsWith(HOME) && !t.url.startsWith("data:") && !t.url.startsWith("blob:");
      urls.put(keep ? t.url : HOME);
      titles.put(keep ? t.title : "");
    }
    prefs.edit().putString("session", urls.toString()).putString("titles", titles.toString())
        .putInt("current", current).apply();
  }

  private int dp(int v) {
    return Math.round(v * getResources().getDisplayMetrics().density);
  }

  private TextView button(String glyph, int label, View.OnClickListener click) {
    TextView b = new TextView(this);
    b.setText(glyph);
    b.setContentDescription(getString(label));
    b.setTextColor(Color.WHITE);
    b.setTextSize(24);
    b.setGravity(Gravity.CENTER);
    b.setOnClickListener(click);
    b.setLayoutParams(new LinearLayout.LayoutParams(dp(44), dp(48)));
    return b;
  }

  private void buildUi() {
    LinearLayout root = new LinearLayout(this);
    root.setOrientation(LinearLayout.VERTICAL);
    root.setBackgroundColor(Color.rgb(18, 20, 25));
    LinearLayout bar = new LinearLayout(this);
    bar.setGravity(Gravity.CENTER_VERTICAL);
    bar.setPadding(dp(4), dp(4), dp(4), dp(4));

    bar.addView(button("‹", R.string.back, v -> back()));
    address = new EditText(this);
    address.setSingleLine(true);
    address.setHint(R.string.hint);
    address.setTextSize(15);
    address.setTextColor(Color.WHITE);
    address.setHintTextColor(Color.GRAY);
    address.setSelectAllOnFocus(true);
    address.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_URI);
    address.setImeOptions(EditorInfo.IME_ACTION_GO);
    address.setOnEditorActionListener((v, action, event) -> {
      if (event == null || event.getAction() == KeyEvent.ACTION_DOWN) open(address.getText().toString());
      return true;
    });
    bar.addView(address, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1));
    tabButton = button("1", R.string.tabs, v -> showTabs());
    tabButton.setTextSize(15);
    bar.addView(tabButton);
    bar.addView(button("⋮", R.string.menu, this::showMenu));
    root.addView(bar);

    progress = new ProgressBar(this, null, android.R.attr.progressBarStyleHorizontal);
    root.addView(progress, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(3)));
    stage = new FrameLayout(this);
    root.addView(stage, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1));
    root.setFocusableInTouchMode(true);

    // Android 15+ dessine sous les barres système : on réserve la place nous-mêmes.
    if (Build.VERSION.SDK_INT >= 30) {
      root.setOnApplyWindowInsetsListener((v, insets) -> {
        android.graphics.Insets i = insets.getInsets(
            WindowInsets.Type.systemBars() | WindowInsets.Type.ime() | WindowInsets.Type.displayCutout());
        v.setPadding(i.left, i.top, i.right, i.bottom);
        return WindowInsets.CONSUMED;
      });
    }
    setContentView(root);
  }

  private int engine() {
    return Math.max(0, Math.min(ENGINES.length - 1, prefs.getInt("engine", 0)));
  }

  private String home() {
    return HOME + "#lang=" + Locale.getDefault().getLanguage() + "&engine=" + ENGINES[engine()];
  }

  private static boolean isWeb(String url) {
    return url.regionMatches(true, 0, "https://", 0, 8) || url.regionMatches(true, 0, "http://", 0, 7);
  }

  /** Adresse saisie : URL, nom de domaine, adresse locale ou recherche. */
  private void open(String text) {
    String t = text.trim();
    if (t.isEmpty()) return;
    String url;
    if (isWeb(t)) url = t;
    else if (t.matches("(?i)^(localhost|\\d{1,3}(\\.\\d{1,3}){3})(:\\d+)?([/?#]\\S*)?$")) url = "http://" + t;
    else if (t.matches("^[^\\s/?#@]+\\.\\p{L}{2,}(:\\d+)?([/?#]\\S*)?$")) url = "https://" + t;
    else url = SEARCH[engine()] + Uri.encode(t);
    ((InputMethodManager) getSystemService(Context.INPUT_METHOD_SERVICE))
        .hideSoftInputFromWindow(address.getWindowToken(), 0);
    address.clearFocus();
    visible().loadUrl(url);
  }

  private WebView createWebView(Tab tab) {
    WebView w = new WebView(this);
    WebSettings s = w.getSettings();
    s.setJavaScriptEnabled(true);
    s.setDomStorageEnabled(true);
    s.setBuiltInZoomControls(true);
    s.setDisplayZoomControls(false);
    s.setUseWideViewPort(true);
    s.setLoadWithOverviewMode(true);
    s.setAllowFileAccess(false);
    s.setAllowContentAccess(false);
    s.setMixedContentMode(WebSettings.MIXED_CONTENT_NEVER_ALLOW);
    // Nécessaire pour que les fenêtres ouvertes par un site gardent le lien avec leur ouvreur.
    s.setSupportMultipleWindows(true);
    if (Build.VERSION.SDK_INT >= 26) s.setSafeBrowsingEnabled(true);
    if (tab.desktop) s.setUserAgentString(desktopAgent());
    w.setWebViewClient(new WebViewClient() {
      @Override
      public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
        Uri u = request.getUrl();
        String scheme = u.getScheme() == null ? "" : u.getScheme().toLowerCase(Locale.ROOT);
        switch (scheme) {
          case "http":
          case "https":
          case "about":
          case "data":
          case "blob":
            return false;
          default:
            external(tab, view, u, scheme, request.hasGesture());
            return true;
        }
      }

      @Override
      public void onPageStarted(WebView view, String url, Bitmap icon) {
        moved(tab, view, url);
      }

      @Override
      public void doUpdateVisitedHistory(WebView view, String url, boolean isReload) {
        // Couvre aussi les changements d'adresse sans rechargement (pushState).
        moved(tab, view, url);
      }

      @Override
      public void onPageFinished(WebView view, String url) {
        moved(tab, view, url);
        if (view.getTitle() != null) tab.title = view.getTitle();
        if (isWeb(url)) remember("history", url, view.getTitle(), 500);
        if (tab.popup) view.evaluateJavascript("!!window.opener", r -> tab.linked = "true".equals(r));
        saveSession();
      }

      @Override
      public void onReceivedSslError(WebView view, SslErrorHandler ssl, SslError error) {
        ssl.cancel();
        if (view == visible() && error.getUrl().equals(tab.url)) toast(R.string.insecure);
      }

      @Override
      public boolean onRenderProcessGone(WebView view, RenderProcessGoneDetail detail) {
        // Sans ce traitement, la mort du moteur de rendu (mémoire) ferme toute l'application.
        handler.post(() -> rendererGone(tab, view));
        return true;
      }
    });
    w.setWebChromeClient(new WebChromeClient() {
      @Override
      public void onProgressChanged(WebView view, int p) {
        if (view == visible()) showProgress(p);
      }

      @Override
      public void onReceivedTitle(WebView view, String title) {
        tab.title = title == null ? "" : title;
      }

      @Override
      public boolean onCreateWindow(WebView view, boolean dialog, boolean userGesture, Message result) {
        if (!userGesture) return false;
        Tab child = new Tab();
        child.popup = true;
        child.linked = true;
        child.opener = tab;
        child.url = "about:blank";
        child.desktop = tab.desktop;
        child.web = createWebView(child);
        tabs.add(child);
        ((WebView.WebViewTransport) result.obj).setWebView(child.web);
        result.sendToTarget();
        leaveFullscreen();
        show(tabs.size() - 1);
        return true;
      }

      @Override
      public void onCloseWindow(WebView window) {
        handler.post(() -> {
          if (tab.popup && tabs.contains(tab)) closeTab(tabs.indexOf(tab));
        });
      }

      @Override
      public void onShowCustomView(View view, CustomViewCallback callback) {
        if (fullscreen != null || tab.web != visible()) {
          callback.onCustomViewHidden();
          return;
        }
        fullscreen = view;
        fullscreenDone = callback;
        view.setBackgroundColor(Color.BLACK);
        ((ViewGroup) getWindow().getDecorView()).addView(view, new FrameLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        immersive(true);
      }

      @Override
      public void onHideCustomView() {
        leaveFullscreen();
      }

      @Override
      public boolean onShowFileChooser(WebView view, ValueCallback<Uri[]> callback, FileChooserParams params) {
        if (fileDone != null) fileDone.onReceiveValue(null);
        fileDone = callback;
        try {
          startActivityForResult(chooser(params), PICK_FILE);
        } catch (ActivityNotFoundException e) {
          fileDone = null;
          return false;
        }
        return true;
      }

      @Override
      public void onPermissionRequest(PermissionRequest request) {
        siteMedia(tab, request);
      }

      @Override
      public void onPermissionRequestCanceled(PermissionRequest request) {
        if (permissionDialog != null) permissionDialog.cancel();
      }

      @Override
      public void onGeolocationPermissionsShowPrompt(String origin, GeolocationPermissions.Callback callback) {
        if (tab.web != visible()) {
          callback.invoke(origin, false, false);
          return;
        }
        String[] system = {Manifest.permission.ACCESS_FINE_LOCATION, Manifest.permission.ACCESS_COARSE_LOCATION};
        if (located.contains(origin) && granted(system, true)) {
          callback.invoke(origin, true, false);
          return;
        }
        ask(origin, getString(R.string.location), system, true, ok -> {
          if (ok) located.add(origin);
          callback.invoke(origin, ok, false);
        });
      }

      @Override
      public void onGeolocationPermissionsHidePrompt() {
        if (permissionDialog != null) permissionDialog.cancel();
      }
    });
    w.setDownloadListener((url, agent, disposition, mime, length) -> download(tab, url, agent, disposition, mime));
    return w;
  }

  private void moved(Tab tab, WebView view, String url) {
    if (url == null || view != tab.web) return;
    tab.url = url;
    if (view == visible()) setAddress(url);
  }

  /** Liens vers d'autres applications : seulement quelques schémas sûrs, sur action de l'utilisateur. */
  private void external(Tab tab, WebView view, Uri u, String scheme, boolean gesture) {
    boolean blankPopup = tab.popup && view.copyBackForwardList().getSize() == 0;
    if (!gesture && !blankPopup) return;
    try {
      if (scheme.equals("intent")) {
        Intent app = Intent.parseUri(u.toString(), Intent.URI_INTENT_SCHEME);
        // Le site ne doit choisir ni un composant précis ni des droits d'accès à nos fichiers.
        app.addCategory(Intent.CATEGORY_BROWSABLE);
        app.setComponent(null);
        app.setSelector(null);
        app.setFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        String inner = app.getData() == null ? "" : String.valueOf(app.getData().getScheme());
        if (inner.equals("file") || inner.equals("content")) return;
        try {
          startActivity(app);
        } catch (ActivityNotFoundException | SecurityException e) {
          String fallback = app.getStringExtra("browser_fallback_url");
          if (fallback != null && isWeb(fallback)) {
            view.loadUrl(fallback);
            return;
          }
        }
      } else if (scheme.equals("mailto") || scheme.equals("tel") || scheme.equals("geo") || scheme.equals("sms")
          || scheme.equals("smsto") || scheme.equals("market")) {
        startActivity(new Intent(Intent.ACTION_VIEW, u));
      }
    } catch (ActivityNotFoundException | SecurityException | java.net.URISyntaxException ignored) {
      // Aucune application pour ce lien, ou lien mal formé.
    }
    if (blankPopup) {
      handler.post(() -> {
        if (tabs.contains(tab)) closeTab(tabs.indexOf(tab));
      });
    }
  }

  private Intent chooser(WebChromeClient.FileChooserParams params) {
    Intent intent = params.createIntent();
    List<String> types = new ArrayList<>();
    boolean unknown = false;
    for (String accept : params.getAcceptTypes()) {
      for (String part : accept.split(",")) {
        String type = part.trim().toLowerCase(Locale.ROOT);
        if (type.startsWith(".")) type = MimeTypeMap.getSingleton().getMimeTypeFromExtension(type.substring(1));
        if (type == null) unknown = true;
        else if (type.contains("/") && !types.contains(type)) types.add(type);
      }
    }
    // Une extension inconnue d'Android ne doit pas griser le fichier attendu par le site.
    intent.setType(!unknown && types.size() == 1 ? types.get(0) : "*/*");
    if (!unknown && types.size() > 1) intent.putExtra(Intent.EXTRA_MIME_TYPES, types.toArray(new String[0]));
    if (params.getMode() == WebChromeClient.FileChooserParams.MODE_OPEN_MULTIPLE) {
      intent.putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true);
    }
    return intent;
  }

  @Override
  protected void onActivityResult(int request, int result, Intent data) {
    if (request != PICK_FILE || fileDone == null) return;
    Uri[] files = WebChromeClient.FileChooserParams.parseResult(result, data);
    ClipData many = result == RESULT_OK && data != null ? data.getClipData() : null;
    if (many != null && many.getItemCount() > 0) {
      files = new Uri[many.getItemCount()];
      for (int i = 0; i < files.length; i++) files[i] = many.getItemAt(i).getUri();
    }
    fileDone.onReceiveValue(files);
    fileDone = null;
  }

  private void siteMedia(Tab tab, PermissionRequest request) {
    List<String> wanted = new ArrayList<>();
    List<String> system = new ArrayList<>();
    StringBuilder text = new StringBuilder();
    for (String r : request.getResources()) {
      if (r.equals(PermissionRequest.RESOURCE_VIDEO_CAPTURE)) {
        wanted.add(r);
        system.add(Manifest.permission.CAMERA);
        text.append(getString(R.string.camera)).append('\n');
      } else if (r.equals(PermissionRequest.RESOURCE_AUDIO_CAPTURE)) {
        wanted.add(r);
        system.add(Manifest.permission.RECORD_AUDIO);
        text.append(getString(R.string.microphone)).append('\n');
      }
    }
    if (wanted.isEmpty() || tab.web != visible()) {
      request.deny();
      return;
    }
    ask(request.getOrigin().toString(), text.toString().trim(), system.toArray(new String[0]), false, ok -> {
      if (ok) request.grant(wanted.toArray(new String[0]));
      else request.deny();
    });
  }

  /** Demande d'abord à l'utilisateur pour ce site, puis à Android si l'application n'a pas le droit. */
  private void ask(String origin, String message, String[] system, boolean any, Consumer<Boolean> done) {
    if (permissionDialog != null || permissionDone != null) {
      done.accept(false);
      return;
    }
    boolean[] answered = {false};
    permissionDialog = new AlertDialog.Builder(this)
        .setTitle(origin)
        .setMessage(message)
        .setPositiveButton(R.string.allow, (d, i) -> {
          answered[0] = true;
          permissionDone = done;
          permissionAny = any;
          if (granted(system, any)) permissionResult(true);
          else requestPermissions(system, ASK_PERMISSION);
        })
        .setNegativeButton(R.string.block, null)
        .create();
    permissionDialog.setOnDismissListener(d -> {
      permissionDialog = null;
      if (!answered[0]) done.accept(false);
    });
    permissionDialog.show();
  }

  private boolean granted(String[] system, boolean any) {
    for (String p : system) {
      boolean ok = checkSelfPermission(p) == PackageManager.PERMISSION_GRANTED;
      if (ok == any) return any;
    }
    return !any;
  }

  private void permissionResult(boolean ok) {
    Consumer<Boolean> done = permissionDone;
    permissionDone = null;
    if (done != null) done.accept(ok);
  }

  @Override
  public void onRequestPermissionsResult(int request, String[] names, int[] results) {
    if (request != ASK_PERMISSION) return;
    permissionResult(names.length > 0 && granted(names, permissionAny));
  }

  private void download(Tab tab, String url, String agent, String disposition, String mime) {
    boolean blankPopup = tab.popup && tab.web != null && tab.web.copyBackForwardList().getSize() == 0;
    // Le contenu blob: appartient à la page d'origine.
    WebView source = blankPopup && tab.opener != null && tab.opener.web != null ? tab.opener.web : tab.web;
    if (isWeb(url)) {
      try {
        DownloadManager.Request r = new DownloadManager.Request(Uri.parse(url));
        String name = safeName(URLUtil.guessFileName(url, disposition, mime));
        String cookie = CookieManager.getInstance().getCookie(url);
        if (cookie != null) r.addRequestHeader("Cookie", cookie);
        if (agent != null) r.addRequestHeader("User-Agent", agent);
        r.setNotificationVisibility(DownloadManager.Request.VISIBILITY_VISIBLE_NOTIFY_COMPLETED);
        if (Build.VERSION.SDK_INT >= 29) r.setDestinationInExternalPublicDir(Environment.DIRECTORY_DOWNLOADS, name);
        else r.setDestinationInExternalFilesDir(this, Environment.DIRECTORY_DOWNLOADS, name);
        ((DownloadManager) getSystemService(Context.DOWNLOAD_SERVICE)).enqueue(r);
        toast(R.string.download);
      } catch (RuntimeException e) {
        // Gestionnaire de téléchargements désactivé, stockage indisponible, adresse refusée.
        toast(R.string.downloadfail);
      }
    } else if (url.startsWith("data:")) {
      saveData(url);
    } else if (url.startsWith("blob:") && source != null) {
      saveBlob(source, url, mime);
    } else {
      toast(R.string.downloadfail);
    }
    if (blankPopup) {
      handler.post(() -> {
        if (tabs.contains(tab)) closeTab(tabs.indexOf(tab));
      });
    }
  }

  private static String safeName(String name) {
    String clean = name.replaceAll("[\\\\/:*?\"<>|\\x00-\\x1f]", "_").replaceFirst("^\\.+", "");
    if (clean.length() > 120) clean = clean.substring(clean.length() - 120);
    return clean.isEmpty() ? "download" : clean;
  }

  private static String fileName(String mime) {
    String ext = mime == null ? null : MimeTypeMap.getSingleton().getExtensionFromMimeType(mime);
    return "download-" + System.currentTimeMillis() + "." + (ext == null ? "bin" : ext);
  }

  private void saveData(String url) {
    int comma = url.indexOf(',');
    if (comma < 0) {
      toast(R.string.downloadfail);
      return;
    }
    String head = url.substring(5, comma);
    String body = url.substring(comma + 1);
    String mime = head.split(";", 2)[0];
    try {
      byte[] bytes = head.endsWith(";base64")
          ? Base64.decode(Uri.decode(body), Base64.DEFAULT)
          : URLDecoder.decode(body.replace("+", "%2B"), "UTF-8").getBytes("UTF-8");
      write(mime.isEmpty() ? "text/plain" : mime, bytes);
    } catch (IllegalArgumentException | IOException e) {
      toast(R.string.downloadfail);
    }
  }

  /** Lit un blob: depuis sa page, sans exposer de pont Java au site. Limité à 20 Mo. */
  private void saveBlob(WebView source, String url, String mime) {
    String js = "(function(){try{var x=new XMLHttpRequest();x.open('GET'," + JSONObject.quote(url) + ",false);"
        + "x.overrideMimeType('text/plain;charset=x-user-defined');x.send();var s=x.responseText;"
        + "if(s.length>20971520)return null;var b='';"
        + "for(var i=0;i<s.length;i+=32768){var c=s.substr(i,32768),a=new Array(c.length);"
        + "for(var j=0;j<c.length;j++)a[j]=c.charCodeAt(j)&255;b+=String.fromCharCode.apply(null,a)}"
        + "return btoa(b)}catch(e){return null}})()";
    source.evaluateJavascript(js, result -> {
      try {
        Object value = new JSONTokener(result).nextValue();
        if (!(value instanceof String)) {
          toast(R.string.downloadfail);
          return;
        }
        write(mime == null || mime.isEmpty() ? "application/octet-stream" : mime,
            Base64.decode((String) value, Base64.DEFAULT));
      } catch (JSONException | IllegalArgumentException | IOException e) {
        toast(R.string.downloadfail);
      }
    });
  }

  private void write(String mime, byte[] bytes) throws IOException {
    String name = fileName(mime);
    if (Build.VERSION.SDK_INT >= 29) {
      ContentValues values = new ContentValues();
      values.put(MediaStore.MediaColumns.DISPLAY_NAME, name);
      values.put(MediaStore.MediaColumns.MIME_TYPE, mime);
      Uri target = getContentResolver().insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values);
      if (target == null) throw new IOException("MediaStore");
      try (OutputStream out = getContentResolver().openOutputStream(target)) {
        if (out == null) throw new IOException("MediaStore");
        out.write(bytes);
      }
    } else {
      try (OutputStream out = new FileOutputStream(new File(getExternalFilesDir(Environment.DIRECTORY_DOWNLOADS), name))) {
        out.write(bytes);
      }
    }
    toast(R.string.saved);
  }

  private void immersive(boolean on) {
    if (on) getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
    else getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
    if (Build.VERSION.SDK_INT >= 30) {
      WindowInsetsController c = getWindow().getInsetsController();
      if (c == null) return;
      c.setSystemBarsBehavior(WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
      if (on) c.hide(WindowInsets.Type.systemBars());
      else c.show(WindowInsets.Type.systemBars());
    } else {
      getWindow().getDecorView().setSystemUiVisibility(on
          ? View.SYSTEM_UI_FLAG_FULLSCREEN | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
              | View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
          : View.SYSTEM_UI_FLAG_VISIBLE);
    }
  }

  private void leaveFullscreen() {
    if (fullscreen == null) return;
    ((ViewGroup) getWindow().getDecorView()).removeView(fullscreen);
    fullscreen = null;
    immersive(false);
    fullscreenDone.onCustomViewHidden();
  }

  private WebView visible() {
    return current < tabs.size() ? tabs.get(current).web : null;
  }

  private void setAddress(String url) {
    if (!address.hasFocus()) address.setText(url.startsWith(HOME) || url.equals("about:blank") ? "" : url);
  }

  private void showProgress(int p) {
    progress.setProgress(p);
    progress.setVisibility(p > 0 && p < 100 ? View.VISIBLE : View.INVISIBLE);
  }

  private void newTab(String url) {
    Tab t = new Tab();
    t.url = url;
    tabs.add(t);
    show(tabs.size() - 1);
  }

  /** Recrée la vue web d'un onglet en veille ou restauré. */
  private void wake(Tab t) {
    if (t.web != null) return;
    t.web = createWebView(t);
    if (t.state == null || t.web.restoreState(t.state) == null) {
      t.web.loadUrl(t.url.startsWith(HOME) ? home() : t.url);
    }
    t.state = null;
  }

  private void show(int index) {
    if (current < tabs.size()) tabs.get(current).used = SystemClock.elapsedRealtime();
    current = index;
    Tab t = tabs.get(index);
    wake(t);
    t.used = SystemClock.elapsedRealtime();
    stage.removeAllViews();
    stage.addView(t.web);
    address.clearFocus();
    setAddress(t.url);
    tabButton.setText(String.valueOf(tabs.size()));
    showProgress(t.web.getProgress());
    saveSession();
    limitLive();
  }

  private boolean needed(Tab t) {
    if (tabs.indexOf(t) == current || t.linked) return true;
    for (Tab other : tabs) if (other.opener == t && other.linked) return true;
    return false;
  }

  /** Libère les onglets cachés les plus anciens au-delà du nombre maximal gardé en mémoire. */
  private void limitLive() {
    List<Tab> hidden = new ArrayList<>();
    for (int i = 0; i < tabs.size(); i++) if (i != current && tabs.get(i).web != null) hidden.add(tabs.get(i));
    Collections.sort(hidden, (a, b) -> Long.compare(b.used, a.used));
    for (int i = maxLive - 1; i < hidden.size(); i++) suspend(hidden.get(i));
  }

  private void suspendHidden(long idle) {
    long now = SystemClock.elapsedRealtime();
    for (Tab t : new ArrayList<>(tabs)) if (t.web != null && now - t.used >= idle) suspend(t);
  }

  private boolean audible() {
    return ((AudioManager) getSystemService(Context.AUDIO_SERVICE)).isMusicActive();
  }

  private void suspend(Tab t) {
    // Tant qu'un son joue, on ne sait pas de quel onglet il vient : on ne libère rien.
    if (t.web == null || needed(t) || audible()) return;
    WebView w = t.web;
    long used = t.used;
    w.evaluateJavascript(BUSY_JS, busy -> {
      if (!"false".equals(busy) || t.web != w || t.used != used || !tabs.contains(t) || needed(t) || audible()) return;
      Bundle state = new Bundle();
      t.state = w.saveState(state) != null ? state : null;
      t.web = null;
      w.destroy();
    });
  }

  private void rendererGone(Tab t, WebView dead) {
    if (isDestroyed() || t.web != dead) return;
    if (t == tabs.get(current)) leaveFullscreen();
    stage.removeView(dead);
    dead.destroy();
    t.web = null;
    t.state = null;
    t.linked = false;
    if (t != tabs.get(current)) return;
    long now = SystemClock.elapsedRealtime();
    // Une page qui fait tomber le moteur en boucle est remplacée par l'accueil.
    if (t.crashed != 0 && now - t.crashed < 15000) t.url = HOME;
    t.crashed = now;
    show(current);
  }

  private void closeTab(int index) {
    Tab t = tabs.get(index);
    Tab shown = tabs.get(current);
    if (index == current) leaveFullscreen();
    tabs.remove(index);
    for (Tab other : tabs) {
      if (other.opener == t) {
        other.opener = null;
        other.linked = false;
      }
    }
    if (t.web != null) {
      stage.removeView(t.web);
      t.web.destroy();
      t.web = null;
    }
    if (current > index) current--;
    if (tabs.isEmpty()) {
      current = 0;
      newTab(HOME);
    } else if (t == shown) {
      // La fermeture d'une fenêtre ouverte par un site ramène à ce site.
      int back = t.opener == null ? -1 : tabs.indexOf(t.opener);
      current = Math.min(current, tabs.size() - 1);
      show(back >= 0 ? back : current);
    } else {
      tabButton.setText(String.valueOf(tabs.size()));
      saveSession();
    }
  }

  private void showTabs() {
    String[] names = new String[tabs.size()];
    for (int i = 0; i < names.length; i++) {
      Tab t = tabs.get(i);
      String name = !t.title.isEmpty() ? t.title : isWeb(t.url) ? t.url : getString(R.string.newtab);
      names[i] = (i == current ? "◆ " : "") + name;
    }
    new AlertDialog.Builder(this)
        .setTitle(R.string.tabs)
        .setItems(names, (d, i) -> {
          // La liste a pu changer pendant que la boîte était ouverte (window.close).
          if (i < tabs.size()) show(i);
        })
        .setPositiveButton(R.string.newtab, (d, i) -> newTab(HOME))
        .setNeutralButton(R.string.close, (d, i) -> closeTab(current))
        .show();
  }

  private void showMenu(View anchor) {
    PopupMenu menu = new PopupMenu(this, anchor);
    int[] items = {R.string.newtab, R.string.reload, R.string.forward, R.string.addbm, R.string.bookmarks,
        R.string.history, R.string.share, R.string.desktop, R.string.engine, R.string.clear, R.string.updates,
        R.string.about};
    for (int i = 0; i < items.length; i++) menu.getMenu().add(Menu.NONE, i, i, items[i]);
    menu.setOnMenuItemClickListener(item -> {
      menuAction(items[item.getItemId()]);
      return true;
    });
    menu.show();
  }

  private void menuAction(int id) {
    WebView w = visible();
    String url = w.getUrl() == null ? "" : w.getUrl();
    if (id == R.string.newtab) newTab(HOME);
    else if (id == R.string.reload) w.reload();
    else if (id == R.string.forward) w.goForward();
    else if (id == R.string.addbm && isWeb(url)) {
      remember("bookmarks", url, w.getTitle(), 1000);
      toast(R.string.added);
    } else if (id == R.string.bookmarks) showList("bookmarks", R.string.bookmarks);
    else if (id == R.string.history) showList("history", R.string.history);
    else if (id == R.string.share && isWeb(url)) {
      Intent send = new Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, url);
      startActivity(Intent.createChooser(send, getString(R.string.share)));
    } else if (id == R.string.desktop) toggleDesktop(tabs.get(current));
    else if (id == R.string.engine) chooseEngine();
    else if (id == R.string.clear) clearData();
    else if (id == R.string.updates) newTab(RELEASES);
    else if (id == R.string.about) about();
  }

  private String desktopAgent() {
    return WebSettings.getDefaultUserAgent(this)
        .replaceFirst("\\(Linux;[^)]*\\)", "(X11; Linux x86_64)").replace(" Mobile ", " ");
  }

  private void toggleDesktop(Tab t) {
    t.desktop = !t.desktop;
    t.web.getSettings().setUserAgentString(t.desktop ? desktopAgent() : null);
    t.web.reload();
  }

  private void chooseEngine() {
    String[] names = {"DuckDuckGo", "Google", "Bing", "Brave Search", "Qwant"};
    new AlertDialog.Builder(this)
        .setTitle(R.string.engine)
        .setSingleChoiceItems(names, engine(), (d, i) -> {
          prefs.edit().putInt("engine", i).apply();
          String url = visible().getUrl();
          if (url != null && url.startsWith(HOME)) visible().loadUrl(home());
          d.dismiss();
        })
        .show();
  }

  private void clearData() {
    new AlertDialog.Builder(this)
        .setTitle(R.string.clear)
        .setPositiveButton(R.string.remove, (d, i) -> {
          prefs.edit().remove("history").apply();
          CookieManager.getInstance().removeAllCookies(null);
          WebStorage.getInstance().deleteAllData();
          GeolocationPermissions.getInstance().clearAll();
          located.clear();
          for (Tab t : tabs) {
            t.state = null;
            if (t.web == null) continue;
            t.web.clearCache(true);
            t.web.clearHistory();
            t.web.clearFormData();
          }
          toast(R.string.cleared);
        })
        .setNegativeButton(R.string.cancel, null)
        .show();
  }

  private void about() {
    String version = "";
    try {
      version = getPackageManager().getPackageInfo(getPackageName(), 0).versionName;
    } catch (Exception ignored) {
      // Version indisponible.
    }
    new AlertDialog.Builder(this)
        .setTitle("RustNav " + version)
        .setMessage(getString(R.string.local) + "\n\nTanox9090 — MIT\ngithub.com/Tanox9090v2/RustNav")
        .setPositiveButton(R.string.close, null)
        .show();
  }

  private JSONArray list(String key) {
    try {
      return new JSONArray(prefs.getString(key, "[]"));
    } catch (JSONException e) {
      return new JSONArray();
    }
  }

  /** Ajoute en tête d'une liste (favoris ou historique), sans doublon. */
  private void remember(String key, String url, String title, int max) {
    JSONArray old = list(key);
    JSONArray next = new JSONArray();
    try {
      next.put(new JSONObject().put("url", url).put("title", title == null || title.isEmpty() ? url : title));
    } catch (JSONException e) {
      return;
    }
    for (int i = 0; i < old.length() && next.length() < max; i++) {
      JSONObject o = old.optJSONObject(i);
      if (o != null && !url.equals(o.optString("url"))) next.put(o);
    }
    prefs.edit().putString(key, next.toString()).apply();
  }

  private void showList(String key, int title) {
    JSONArray items = list(key);
    if (items.length() == 0) {
      toast(R.string.empty);
      return;
    }
    String[] names = new String[items.length()];
    for (int i = 0; i < names.length; i++) {
      JSONObject o = items.optJSONObject(i);
      names[i] = o == null ? "" : o.optString("title");
    }
    AlertDialog dialog = new AlertDialog.Builder(this)
        .setTitle(title)
        .setItems(names, (d, i) -> {
          JSONObject o = items.optJSONObject(i);
          if (o != null) visible().loadUrl(o.optString("url"));
        })
        .setPositiveButton(R.string.close, null)
        .create();
    dialog.show();
    // Appui long : supprimer l'entrée.
    dialog.getListView().setOnItemLongClickListener((parent, view, position, id) -> {
      items.remove(position);
      prefs.edit().putString(key, items.toString()).apply();
      dialog.dismiss();
      showList(key, title);
      return true;
    });
  }

  private void toast(int text) {
    Toast.makeText(this, text, Toast.LENGTH_SHORT).show();
  }

  private void back() {
    if (fullscreen != null) leaveFullscreen();
    else if (visible().canGoBack()) visible().goBack();
    else if (tabs.size() > 1) closeTab(current);
    else moveTaskToBack(true);
  }

  @SuppressWarnings("deprecation")
  @Override
  public void onBackPressed() {
    back();
  }
}
