package io.github.tanox9090.rustnav;

import android.app.Activity;
import android.app.AlertDialog;
import android.app.DownloadManager;
import android.content.ActivityNotFoundException;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.graphics.Bitmap;
import android.graphics.Color;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Environment;
import android.text.InputType;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.Menu;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowInsets;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputMethodManager;
import android.webkit.CookieManager;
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

import java.util.ArrayList;
import java.util.List;
import java.util.Locale;

public class MainActivity extends Activity {
  private static final String HOME = "file:///android_asset/home.html";
  private static final String RELEASES = "https://github.com/Tanox9090v2/RustNav/releases/latest";
  private static final String[] ENGINES = {"duckduckgo", "google", "bing", "brave", "qwant"};
  private static final String[] SEARCH = {
      "https://duckduckgo.com/?q=", "https://www.google.com/search?q=", "https://www.bing.com/search?q=",
      "https://search.brave.com/search?q=", "https://www.qwant.com/?q="};
  private static final int PICK_FILE = 1;

  private final List<WebView> tabs = new ArrayList<>();
  private int current;
  private SharedPreferences prefs;
  private FrameLayout stage;
  private EditText address;
  private TextView tabButton;
  private ProgressBar progress;
  private View fullscreen;
  private WebChromeClient.CustomViewCallback fullscreenDone;
  private ValueCallback<Uri[]> fileDone;

  @Override
  protected void onCreate(Bundle state) {
    super.onCreate(state);
    prefs = getSharedPreferences("rustnav", MODE_PRIVATE);
    buildUi();
    Uri link = getIntent() != null ? getIntent().getData() : null;
    int saved = prefs.getInt("current", 0);
    JSONArray session = list("session");
    for (int i = 0; i < session.length(); i++) newTab(session.optString(i, HOME));
    if (link != null && isWeb(link.toString())) newTab(link.toString());
    else if (tabs.isEmpty()) newTab(home());
    else show(Math.max(0, Math.min(saved, tabs.size() - 1)));
  }

  @Override
  protected void onNewIntent(Intent intent) {
    super.onNewIntent(intent);
    Uri link = intent.getData();
    if (link != null && isWeb(link.toString())) newTab(link.toString());
  }

  @Override
  protected void onPause() {
    super.onPause();
    saveSession();
  }

  /** Onglets ouverts, pour les retrouver au prochain lancement (même après un arrêt forcé). */
  private void saveSession() {
    JSONArray urls = new JSONArray();
    for (WebView w : tabs) {
      String u = w.getUrl();
      urls.put(u == null || u.startsWith(HOME) ? HOME : u);
    }
    prefs.edit().putString("session", urls.toString()).putInt("current", current).apply();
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
    return url.startsWith("https://") || url.startsWith("http://");
  }

  /** Adresse saisie : URL, nom de domaine ou recherche. */
  private void open(String text) {
    String t = text.trim();
    if (t.isEmpty()) return;
    String url;
    if (isWeb(t)) url = t;
    else if (!t.contains(" ") && t.matches("(?i)^[^/]+\\.[a-z]{2,}(:\\d+)?(/.*)?$")) url = "https://" + t;
    else url = SEARCH[engine()] + Uri.encode(t);
    ((InputMethodManager) getSystemService(Context.INPUT_METHOD_SERVICE))
        .hideSoftInputFromWindow(address.getWindowToken(), 0);
    address.clearFocus();
    visible().loadUrl(url);
  }

  private WebView createWebView() {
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
    if (Build.VERSION.SDK_INT >= 26) s.setSafeBrowsingEnabled(true);
    w.setWebViewClient(new WebViewClient() {
      @Override
      public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
        Uri u = request.getUrl();
        String scheme = u.getScheme() == null ? "" : u.getScheme();
        if (scheme.equals("http") || scheme.equals("https")) return false;
        // Seuls quelques schémas sûrs sont confiés à d'autres applications, sur action de l'utilisateur.
        if (request.hasGesture() && (scheme.equals("mailto") || scheme.equals("tel") || scheme.equals("geo"))) {
          try {
            startActivity(new Intent(Intent.ACTION_VIEW, u));
          } catch (ActivityNotFoundException ignored) {
            // Aucune application pour ce lien.
          }
        }
        return true;
      }

      @Override
      public void onPageStarted(WebView view, String url, Bitmap icon) {
        if (view == visible()) setAddress(url);
      }

      @Override
      public void onPageFinished(WebView view, String url) {
        if (view == visible()) setAddress(url);
        if (isWeb(url)) remember("history", url, view.getTitle(), 500);
        saveSession();
      }
    });
    w.setWebChromeClient(new WebChromeClient() {
      @Override
      public void onProgressChanged(WebView view, int p) {
        if (view != visible()) return;
        progress.setProgress(p);
        progress.setVisibility(p < 100 ? View.VISIBLE : View.INVISIBLE);
      }

      @Override
      public void onShowCustomView(View view, CustomViewCallback callback) {
        fullscreen = view;
        fullscreenDone = callback;
        view.setBackgroundColor(Color.BLACK);
        ((ViewGroup) getWindow().getDecorView()).addView(view);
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
          startActivityForResult(params.createIntent(), PICK_FILE);
        } catch (ActivityNotFoundException e) {
          fileDone = null;
          return false;
        }
        return true;
      }
    });
    w.setDownloadListener((url, agent, disposition, mime, length) -> {
      if (!isWeb(url)) return;
      DownloadManager.Request r = new DownloadManager.Request(Uri.parse(url));
      String name = URLUtil.guessFileName(url, disposition, mime);
      String cookie = CookieManager.getInstance().getCookie(url);
      if (cookie != null) r.addRequestHeader("Cookie", cookie);
      r.addRequestHeader("User-Agent", agent);
      r.setNotificationVisibility(DownloadManager.Request.VISIBILITY_VISIBLE_NOTIFY_COMPLETED);
      if (Build.VERSION.SDK_INT >= 29) r.setDestinationInExternalPublicDir(Environment.DIRECTORY_DOWNLOADS, name);
      else r.setDestinationInExternalFilesDir(this, Environment.DIRECTORY_DOWNLOADS, name);
      ((DownloadManager) getSystemService(Context.DOWNLOAD_SERVICE)).enqueue(r);
      toast(R.string.download);
    });
    return w;
  }

  @Override
  protected void onActivityResult(int request, int result, Intent data) {
    if (request == PICK_FILE && fileDone != null) {
      fileDone.onReceiveValue(WebChromeClient.FileChooserParams.parseResult(result, data));
      fileDone = null;
    }
  }

  private void leaveFullscreen() {
    if (fullscreen == null) return;
    ((ViewGroup) getWindow().getDecorView()).removeView(fullscreen);
    fullscreen = null;
    fullscreenDone.onCustomViewHidden();
  }

  private WebView visible() {
    return current < tabs.size() ? tabs.get(current) : null;
  }

  private void setAddress(String url) {
    if (!address.hasFocus()) address.setText(url.startsWith(HOME) ? "" : url);
  }

  private void newTab(String url) {
    WebView w = createWebView();
    tabs.add(w);
    w.loadUrl(url.startsWith(HOME) ? home() : url);
    show(tabs.size() - 1);
  }

  private void show(int index) {
    current = index;
    WebView w = tabs.get(index);
    stage.removeAllViews();
    stage.addView(w);
    address.clearFocus();
    setAddress(w.getUrl() == null ? HOME : w.getUrl());
    tabButton.setText(String.valueOf(tabs.size()));
    progress.setVisibility(View.INVISIBLE);
  }

  private void closeTab(int index) {
    WebView w = tabs.remove(index);
    stage.removeView(w);
    w.destroy();
    if (current > index) current--;
    if (tabs.isEmpty()) newTab(home());
    else show(Math.min(current, tabs.size() - 1));
  }

  private void showTabs() {
    String[] names = new String[tabs.size()];
    for (int i = 0; i < names.length; i++) {
      String t = tabs.get(i).getTitle();
      names[i] = (i == current ? "◆ " : "") + (t == null || t.isEmpty() ? getString(R.string.newtab) : t);
    }
    new AlertDialog.Builder(this)
        .setTitle(R.string.tabs)
        .setItems(names, (d, i) -> show(i))
        .setPositiveButton(R.string.newtab, (d, i) -> newTab(home()))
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
    if (id == R.string.newtab) newTab(home());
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
    } else if (id == R.string.desktop) toggleDesktop(w);
    else if (id == R.string.engine) chooseEngine();
    else if (id == R.string.clear) clearData();
    else if (id == R.string.updates) newTab(RELEASES);
    else if (id == R.string.about) about();
  }

  private void toggleDesktop(WebView w) {
    WebSettings s = w.getSettings();
    if (!s.getUserAgentString().contains("X11; Linux x86_64")) {
      s.setUserAgentString(WebSettings.getDefaultUserAgent(this)
          .replaceFirst("\\(Linux;[^)]*\\)", "(X11; Linux x86_64)").replace(" Mobile ", " "));
    } else {
      s.setUserAgentString(null);
    }
    w.reload();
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
          for (WebView w : tabs) {
            w.clearCache(true);
            w.clearHistory();
            w.clearFormData();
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
    for (int i = 0; i < names.length; i++) names[i] = items.optJSONObject(i).optString("title");
    AlertDialog dialog = new AlertDialog.Builder(this)
        .setTitle(title)
        .setItems(names, (d, i) -> visible().loadUrl(items.optJSONObject(i).optString("url")))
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
