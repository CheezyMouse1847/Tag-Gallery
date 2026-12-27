package pl.tagallery;

import android.Manifest;
import android.app.Activity;
import android.app.AlertDialog;
import android.app.DownloadManager;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.PackageManager;
import android.net.Uri;
import android.os.Bundle;
import android.os.Environment;
import android.text.InputType;
import android.view.Menu;
import android.view.MenuItem;
import android.view.View;
import android.view.ViewGroup;
import android.webkit.CookieManager;
import android.webkit.DownloadListener;
import android.webkit.PermissionRequest;
import android.webkit.URLUtil;
import android.webkit.ValueCallback;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceError;
import android.webkit.WebResourceRequest;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.ProgressBar;
import android.widget.Toast;

import java.util.ArrayList;
import java.util.List;

/**
 * Tag Gallery — cienki kontener WebView (czysty framework, bez AndroidX).
 *
 * Domyślnie ładuje wersję Pages; adres zapisany w SharedPreferences
 * (klucz "url") pozwala wskazać serwer PC w sieci LAN (http).
 */
public class MainActivity extends Activity {

    private static final String DEFAULT_URL =
            "https://cheezymouse1847.github.io/Tag-Gallery/app/";
    private static final String PREFS_NAME = "tagallery";
    private static final String KEY_URL = "url";

    private static final int FILE_CHOOSER_REQUEST_CODE = 1001;
    private static final int PERMISSION_REQUEST_CODE = 1002;

    private static final int MENU_SERVER = 1;
    private static final int MENU_PAGES = 2;
    private static final int MENU_REFRESH = 3;

    private WebView webView;
    private ProgressBar progressBar;
    private SharedPreferences prefs;
    private String currentUrl;
    private ValueCallback<Uri[]> filePathCallback;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);

        prefs = getSharedPreferences(PREFS_NAME, MODE_PRIVATE);
        currentUrl = prefs.getString(KEY_URL, DEFAULT_URL);

        // Układ: pasek postępu na górze + WebView na cały ekran.
        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);

        progressBar = new ProgressBar(this, null,
                android.R.attr.progressBarStyleHorizontal);
        progressBar.setMax(100);
        progressBar.setVisibility(View.GONE);
        root.addView(progressBar, new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT));

        webView = new WebView(this);
        root.addView(webView, new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, 0, 1.0f));
        setContentView(root);

        WebSettings settings = webView.getSettings();
        settings.setJavaScriptEnabled(true);
        settings.setDomStorageEnabled(true);
        settings.setDatabaseEnabled(true);
        settings.setMediaPlaybackRequiresUserGesture(false);
        CookieManager.getInstance().setAcceptThirdPartyCookies(webView, true);

        webView.setWebViewClient(new TagWebViewClient(this));

        webView.setWebChromeClient(new TagWebChromeClient(this));

        webView.setDownloadListener(new TagDownloadListener(this));

        requestRuntimePermissionsIfNeeded();
        webView.loadUrl(currentUrl);
    }

    private void requestRuntimePermissionsIfNeeded() {
        List<String> missing = new ArrayList<>();
        if (checkSelfPermission(Manifest.permission.CAMERA)
                != PackageManager.PERMISSION_GRANTED) {
            missing.add(Manifest.permission.CAMERA);
        }
        if (checkSelfPermission(Manifest.permission.RECORD_AUDIO)
                != PackageManager.PERMISSION_GRANTED) {
            missing.add(Manifest.permission.RECORD_AUDIO);
        }
        if (!missing.isEmpty()) {
            requestPermissions(missing.toArray(new String[0]), PERMISSION_REQUEST_CODE);
        }
    }

    @Override
    public boolean onCreateOptionsMenu(Menu menu) {
        menu.add(0, MENU_SERVER, 0, "Adres serwera…");
        menu.add(0, MENU_PAGES, 0, "Wersja webowa (Pages)");
        menu.add(0, MENU_REFRESH, 0, "Odśwież");
        return true;
    }

    @Override
    public boolean onOptionsItemSelected(MenuItem item) {
        switch (item.getItemId()) {
            case MENU_SERVER:
                showServerDialog();
                return true;
            case MENU_PAGES:
                currentUrl = DEFAULT_URL;
                prefs.edit().remove(KEY_URL).apply();
                webView.loadUrl(DEFAULT_URL);
                return true;
            case MENU_REFRESH:
                webView.reload();
                return true;
            default:
                return super.onOptionsItemSelected(item);
        }
    }

    private void showServerDialog() {
        final EditText input = new EditText(this);
        input.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_URI);
        input.setHint("http://192.168.1.50:3037");
        input.setText(currentUrl);
        input.setSelection(input.getText().length());

        new AlertDialog.Builder(this)
                .setTitle("Adres serwera")
                .setMessage("Adres aplikacji (serwer PC po LAN lub wersja Pages):")
                .setView(input)
                .setPositiveButton("Zapisz", (dialog, which) -> {
                    String url = input.getText().toString().trim();
                    if (url.isEmpty()) {
                        Toast.makeText(MainActivity.this,
                                "Nie podano adresu", Toast.LENGTH_SHORT).show();
                        return;
                    }
                    if (!url.contains("://")) {
                        url = "http://" + url;
                    }
                    currentUrl = url;
                    prefs.edit().putString(KEY_URL, url).apply();
                    webView.loadUrl(url);
                })
                .setNegativeButton("Anuluj", null)
                .show();
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (requestCode != FILE_CHOOSER_REQUEST_CODE || filePathCallback == null) {
            return;
        }

        Uri[] results = null;
        if (resultCode == RESULT_OK && data != null) {
            if (data.getClipData() != null) {
                int count = data.getClipData().getItemCount();
                results = new Uri[count];
                for (int i = 0; i < count; i++) {
                    results[i] = data.getClipData().getItemAt(i).getUri();
                }
            } else if (data.getData() != null) {
                results = new Uri[]{data.getData()};
            }
        }
        filePathCallback.onReceiveValue(results);
        filePathCallback = null;
    }

    @Override
    public void onBackPressed() {
        if (webView != null && webView.canGoBack()) {
            webView.goBack();
        } else {
            super.onBackPressed();
        }
    }

    @Override
    protected void onDestroy() {
        if (filePathCallback != null) {
            filePathCallback.onReceiveValue(null);
            filePathCallback = null;
        }
        if (webView != null) {
            webView.destroy();
        }
        super.onDestroy();
    }

    // Statyczne klasy zagnieżdżone zamiast anonimowych/niestatycznych:
    // d8 z build-tools 34 (R8 8.2.2-dev) pada z NPE na niestatycznych
    // klasach wewnętrznych pochodnych klas bibliotecznych.
    private static class TagWebViewClient extends WebViewClient {
        private final MainActivity activity;

        TagWebViewClient(MainActivity activity) {
            this.activity = activity;
        }

        @Override
        public void onReceivedError(WebView view, WebResourceRequest request,
                                    WebResourceError error) {
            super.onReceivedError(view, request, error);
            if (request.isForMainFrame()) {
                Toast.makeText(activity,
                        "Błąd ładowania strony: " + error.getDescription(),
                        Toast.LENGTH_LONG).show();
            }
        }
    }

    private static class TagWebChromeClient extends WebChromeClient {
        private final MainActivity activity;

        TagWebChromeClient(MainActivity activity) {
            this.activity = activity;
        }

        @Override
        public void onProgressChanged(WebView view, int newProgress) {
            activity.progressBar.setProgress(newProgress);
            activity.progressBar.setVisibility(
                    newProgress >= 100 ? View.GONE : View.VISIBLE);
        }

        @Override
        public boolean onShowFileChooser(WebView webView,
                                         ValueCallback<Uri[]> callback,
                                         FileChooserParams fileChooserParams) {
            if (activity.filePathCallback != null) {
                activity.filePathCallback.onReceiveValue(null);
            }
            activity.filePathCallback = callback;

            Intent intent = new Intent(Intent.ACTION_GET_CONTENT);
            intent.addCategory(Intent.CATEGORY_OPENABLE);
            intent.setType("*/*");

            try {
                activity.startActivityForResult(intent, FILE_CHOOSER_REQUEST_CODE);
                return true;
            } catch (Exception e) {
                activity.filePathCallback = null;
                Toast.makeText(activity,
                        "Brak aplikacji do wyboru plików",
                        Toast.LENGTH_SHORT).show();
                return false;
            }
        }

        @Override
        public void onPermissionRequest(PermissionRequest request) {
            // Kamera/mikrofon są potrzebne trybowi testowemu kamery
            // i funkcji whistle; adres serwera ustawia świadomie użytkownik.
            request.grant(request.getResources());
        }
    }

    private static class TagDownloadListener implements DownloadListener {
        private final MainActivity activity;

        TagDownloadListener(MainActivity activity) {
            this.activity = activity;
        }

        @Override
        public void onDownloadStart(String url, String userAgent,
                                    String contentDisposition, String mimeType,
                                    long contentLength) {
            String filename = URLUtil.guessFileName(url, contentDisposition, mimeType);

            DownloadManager.Request request =
                    new DownloadManager.Request(Uri.parse(url));
            request.setMimeType(mimeType);
            request.addRequestHeader("User-Agent", userAgent);
            String cookie = CookieManager.getInstance().getCookie(url);
            if (cookie != null) {
                request.addRequestHeader("Cookie", cookie);
            }
            request.setTitle(filename);
            request.setDescription("Tag Gallery: pobieranie pliku");
            request.setDestinationInExternalPublicDir(
                    Environment.DIRECTORY_DOWNLOADS, filename);
            request.setNotificationVisibility(
                    DownloadManager.Request.VISIBILITY_VISIBLE_NOTIFY_COMPLETED);

            DownloadManager manager = (DownloadManager)
                    activity.getSystemService(Context.DOWNLOAD_SERVICE);
            if (manager != null) {
                manager.enqueue(request);
                Toast.makeText(activity,
                        "Rozpoczęto pobieranie: " + filename,
                        Toast.LENGTH_SHORT).show();
            }
        }
    }
}
