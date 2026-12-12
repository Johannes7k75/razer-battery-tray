#include <gtk/gtk.h>

extern int settings_tick(void *);
extern void settings_edit(void *, const char *, const char *, const char *);

static void *state;
static GMainLoop *loop;
static GtkWindow *window;
static GtkWidget *devices, *sources, *message, *empty, *notifications,
    *threshold, *hide, *startup;
static GtkWidget *swatches[5], *limits[3], *ranges[4];
static gboolean updating;
static GHashTable *rows;

typedef struct {
  GtkWidget *parent, *frame, *title, *subtitle, *toggle, *alias, *digits,
      *offline, *preview, *interval;
  gboolean seen;
} Row;

static GtkWidget *box(GtkOrientation orientation, int spacing) {
  return gtk_box_new(orientation, spacing);
}
static GtkWidget *add(GtkWidget *parent, GtkWidget *child) {
  gtk_box_append(GTK_BOX(parent), child);
  return child;
}
static void margin(GtkWidget *w, int n) {
  gtk_widget_set_margin_start(w, n);
  gtk_widget_set_margin_end(w, n);
  gtk_widget_set_margin_top(w, n);
  gtk_widget_set_margin_bottom(w, n);
}
static GtkWidget *label(GtkWidget *parent, const char *text,
                        const char *style) {
  GtkWidget *w = add(parent, gtk_label_new(text));
  gtk_label_set_xalign(GTK_LABEL(w), 0);
  gtk_label_set_wrap(GTK_LABEL(w), TRUE);
  gtk_label_set_wrap_mode(GTK_LABEL(w), PANGO_WRAP_WORD_CHAR);
  gtk_widget_set_hexpand(w, TRUE);
  if (style)
    gtk_widget_add_css_class(w, style);
  return w;
}
static void changed(GtkWidget *w, gpointer field) {
  if (updating)
    return;
  const char *key = g_object_get_data(G_OBJECT(w), "key");
  const char *value = "";
  char buf[32];
  if (GTK_IS_CHECK_BUTTON(w))
    value = gtk_check_button_get_active(GTK_CHECK_BUTTON(w)) ? "1" : "0";
  else if (GTK_IS_SPIN_BUTTON(w)) {
    g_snprintf(buf, sizeof buf, "%d",
               gtk_spin_button_get_value_as_int(GTK_SPIN_BUTTON(w)));
    value = buf;
  } else if (GTK_IS_ENTRY(w))
    value = gtk_editable_get_text(GTK_EDITABLE(w));
  else if (GTK_IS_COLOR_DIALOG_BUTTON(w)) {
    const GdkRGBA *c =
        gtk_color_dialog_button_get_rgba(GTK_COLOR_DIALOG_BUTTON(w));
    g_snprintf(buf, sizeof buf, "#%02x%02x%02x", (int)(c->red * 255 + 0.5),
               (int)(c->green * 255 + 0.5), (int)(c->blue * 255 + 0.5));
    value = buf;
  }
  settings_edit(state, key ? key : "", field, value);
}
static void color_changed(GtkWidget *w, GParamSpec *spec, gpointer data) {
  (void)spec;
  changed(w, data);
}
static GtkWidget *bind_field(GtkWidget *parent, GtkWidget *w, const char *key,
                             const char *signal, const char *field) {
  g_object_set_data_full(G_OBJECT(w), "key", g_strdup(key), g_free);
  gtk_widget_set_valign(w, GTK_ALIGN_CENTER);
  g_signal_connect(w, signal,
                   GTK_IS_COLOR_DIALOG_BUTTON(w) ? G_CALLBACK(color_changed)
                                                 : G_CALLBACK(changed),
                   (gpointer)field);
  return add(parent, w);
}
static GtkWidget *check(GtkWidget *parent, const char *title, const char *key,
                        const char *field) {
  return bind_field(parent, gtk_check_button_new_with_label(title), key,
                    "toggled", field);
}
static GtkWidget *spin(GtkWidget *parent, int max, const char *key,
                       const char *field) {
  return bind_field(parent, gtk_spin_button_new_with_range(1, max, 1), key,
                    "value-changed", field);
}
static void toggle(GtkWidget *w, int value) {
  gtk_check_button_set_active(GTK_CHECK_BUTTON(w), value);
}
static void button(GtkWidget *parent, const char *text, const char *action) {
  bind_field(parent, gtk_button_new_with_label(text), "", "clicked", action);
}
static Row *row(GtkWidget *parent, const char *key, const char *title,
                const char *subtitle, int enabled) {
  g_autofree char *id =
      g_strconcat(parent == devices ? "device:" : "source:", key, NULL);
  Row *r = g_hash_table_lookup(rows, id);
  if (!r) {
    r = g_new0(Row, 1);
    g_hash_table_insert(rows, g_strdup(id), r);
    r->parent = parent;
    r->frame = add(parent, gtk_frame_new(NULL));
    GtkWidget *body = box(GTK_ORIENTATION_VERTICAL, 12);
    margin(body, 14);
    gtk_frame_set_child(GTK_FRAME(r->frame), body);
    GtkWidget *line = add(body, box(GTK_ORIENTATION_HORIZONTAL, 14));
    if (parent == devices) {
      r->preview = add(line, gtk_image_new());
      gtk_image_set_pixel_size(GTK_IMAGE(r->preview), 40);
    }
    GtkWidget *info = add(line, box(GTK_ORIENTATION_VERTICAL, 4));
    r->title = label(info, "", "heading");
    r->subtitle = label(info, "", "dim-label");
    if (parent == devices) {
      r->toggle = check(line, "Show in tray", key, "visible");
      GtkWidget *options = add(body, box(GTK_ORIENTATION_HORIZONTAL, 12));
      GtkWidget *alias_field = add(options, box(GTK_ORIENTATION_VERTICAL, 4));
      gtk_widget_set_hexpand(alias_field, TRUE);
      GtkWidget *alias_label = label(alias_field, "", "dim-label");
      gtk_label_set_markup(GTK_LABEL(alias_label),
                           "<small>Display name</small>");
      r->alias =
          bind_field(alias_field, gtk_entry_new(), key, "changed", "alias");
      gtk_label_set_mnemonic_widget(GTK_LABEL(alias_label), r->alias);
      gtk_widget_set_hexpand(r->alias, TRUE);
      r->digits = check(options, "Show digits", key, "digits");
      r->offline = check(options, "Hide offline", key, "offline");
      gtk_widget_set_valign(r->digits, GTK_ALIGN_END);
      gtk_widget_set_valign(r->offline, GTK_ALIGN_END);
    } else {
      r->toggle = check(line, "Enabled", key, "enabled");
      r->interval = spin(line, 3600, key, "interval");
      gtk_widget_set_tooltip_text(r->interval, "Refresh interval in seconds");
      add(line, gtk_label_new("s"));
    }
  }
  r->seen = TRUE;
  gtk_label_set_text(GTK_LABEL(r->title), title);
  gtk_label_set_text(GTK_LABEL(r->subtitle), subtitle);
  toggle(r->toggle, enabled);
  return r;
}
void begin_rows(void) {
  updating = TRUE;
  GHashTableIter iter;
  gpointer value;
  g_hash_table_iter_init(&iter, rows);
  while (g_hash_table_iter_next(&iter, NULL, &value))
    ((Row *)value)->seen = FALSE;
}
void device_row(const char *key, const char *name, const char *status,
                const char *alias, const unsigned char *pixels, int visible,
                int digits, int offline) {
  Row *r = row(devices, key, name, status, visible);
  GBytes *bytes = g_bytes_new(pixels, 64 * 64 * 4);
  GdkTexture *texture = gdk_memory_texture_new(
      64, 64, GDK_MEMORY_R8G8B8A8_PREMULTIPLIED, bytes, 256);
  gtk_image_set_from_paintable(GTK_IMAGE(r->preview), GDK_PAINTABLE(texture));
  g_object_unref(texture);
  g_bytes_unref(bytes);
  toggle(r->digits, digits);
  toggle(r->offline, offline);
  if (g_strcmp0(gtk_editable_get_text(GTK_EDITABLE(r->alias)), alias) &&
      (!gtk_window_get_focus(window) ||
       !gtk_widget_is_ancestor(gtk_window_get_focus(window), r->alias)))
    gtk_editable_set_text(GTK_EDITABLE(r->alias), alias);
}
void set_palette(const unsigned *colors, const unsigned char *levels) {
  for (int i = 0; i < 5; i++) {
    unsigned color = colors[i];
    GdkRGBA rgba = {((color >> 16) & 255) / 255., ((color >> 8) & 255) / 255.,
                    (color & 255) / 255., 1.};
    gtk_color_dialog_button_set_rgba(GTK_COLOR_DIALOG_BUTTON(swatches[i]),
                                     &rgba);
    if (i < 3) {
      gtk_spin_button_set_range(GTK_SPIN_BUTTON(limits[i]),
                                i == 0 ? 1 : levels[i - 1] + 1,
                                i == 2 ? 99 : levels[i + 1] - 1);
      gtk_spin_button_set_value(GTK_SPIN_BUTTON(limits[i]), levels[i]);
    }
    if (i < 4) {
      char text[32];
      g_snprintf(text, sizeof text, "%d–%d%%", i == 0 ? 0 : levels[i - 1] + 1,
                 i == 3 ? 100 : levels[i]);
      gtk_label_set_text(GTK_LABEL(ranges[i]), text);
    }
  }
}
void source_row(const char *key, const char *status, int enabled,
                int interval) {
  const char *name =
      g_str_has_prefix(key, "external/") ? key + strlen("external/") : key;
  Row *r = row(sources, key, name, status, enabled);
  gtk_spin_button_set_value(GTK_SPIN_BUTTON(r->interval), interval);
}
void finish_rows(int notify, int level, int offline, int login,
                 const char *error) {
  GHashTableIter iter;
  gpointer value;
  gboolean has_devices = FALSE;
  g_hash_table_iter_init(&iter, rows);
  while (g_hash_table_iter_next(&iter, NULL, &value)) {
    Row *r = value;
    if (!r->seen) {
      gtk_box_remove(GTK_BOX(r->parent), r->frame);
      g_hash_table_iter_remove(&iter);
    } else if (r->parent == devices)
      has_devices = TRUE;
  }
  gtk_widget_set_visible(empty, !has_devices);
  toggle(notifications, notify);
  toggle(hide, offline);
  toggle(startup, login);
  gtk_spin_button_set_value(GTK_SPIN_BUTTON(threshold), level);
  gtk_label_set_text(GTK_LABEL(message), error);
  gtk_widget_set_visible(message, *error);
  updating = FALSE;
}
static GtkWidget *page(GtkStack *stack, const char *name) {
  GtkWidget *scroller = gtk_scrolled_window_new();
  GtkWidget *content = box(GTK_ORIENTATION_VERTICAL, 12);
  gtk_scrolled_window_set_policy(GTK_SCROLLED_WINDOW(scroller),
                                 GTK_POLICY_NEVER, GTK_POLICY_AUTOMATIC);
  margin(content, 20);
  gtk_scrolled_window_set_child(GTK_SCROLLED_WINDOW(scroller), content);
  gtk_stack_add_titled(stack, scroller, name, name);
  return content;
}
static gboolean tick(gpointer data) {
  (void)data;
  int action = settings_tick(state);
  if (action == 1)
    gtk_window_present(window);
  if (action == 2) {
    g_main_loop_quit(loop);
    return G_SOURCE_REMOVE;
  }
  return G_SOURCE_CONTINUE;
}
static void style_scrollbars(GtkWindow *settings) {
  // Breeze's 6px slider plus two 5px borders and two -9px margins
  // measures -2px across. Only adjust the short axis of each slider.
  const char *css =
      ".razer-settings scrollbar.vertical slider { min-width: 10px; }"
      ".razer-settings scrollbar.horizontal slider { min-height: 10px; }";
  g_autoptr(GtkCssProvider) provider = gtk_css_provider_new();
#if GTK_CHECK_VERSION(4, 12, 0)
  gtk_css_provider_load_from_string(provider, css);
#else
  gtk_css_provider_load_from_data(provider, css, -1);
#endif
  gtk_widget_add_css_class(GTK_WIDGET(settings), "razer-settings");
  gtk_style_context_add_provider_for_display(
      gtk_widget_get_display(GTK_WIDGET(settings)),
      GTK_STYLE_PROVIDER(provider), GTK_STYLE_PROVIDER_PRIORITY_APPLICATION);
}

int settings_run(void *bridge, const char *dir, int show) {
  if (!gtk_init_check())
    return 1;
  state = bridge;
  rows = g_hash_table_new_full(g_str_hash, g_str_equal, g_free, g_free);
  loop = g_main_loop_new(NULL, FALSE);
  window = GTK_WINDOW(gtk_window_new());
  style_scrollbars(window);
  gtk_window_set_title(window, "Razer Battery Tray");
  gtk_window_set_default_size(window, 680, 510);
  gtk_window_set_hide_on_close(window, TRUE);
  GtkWidget *root = box(GTK_ORIENTATION_VERTICAL, 0);
  gtk_window_set_child(window, root);
  GtkWidget *stack = gtk_stack_new();
  GtkWidget *switcher = add(root, gtk_stack_switcher_new());
  gtk_stack_switcher_set_stack(GTK_STACK_SWITCHER(switcher), GTK_STACK(stack));
  gtk_widget_set_halign(switcher, GTK_ALIGN_CENTER);
  margin(switcher, 12);
  add(root, gtk_separator_new(GTK_ORIENTATION_HORIZONTAL));
  gtk_widget_set_vexpand(stack, TRUE);
  add(root, stack);
  devices = page(GTK_STACK(stack), "Devices");
  empty = label(devices,
                "No battery devices detected. Check the Collectors tab for "
                "connection details.",
                "dim-label");
  sources = page(GTK_STACK(stack), "Collectors");
  g_autofree char *uri = g_filename_to_uri(dir, NULL, NULL);
  GtkWidget *link = add(
      sources, gtk_link_button_new_with_label(uri, "Open collector folder"));
  gtk_widget_set_halign(link, GTK_ALIGN_START);
  label(sources,
        "Enabled collectors run as your user. Intervals are in seconds.",
        "dim-label");
  GtkWidget *colors = page(GTK_STACK(stack), "Icon colors");
  const char *names[] = {"Critical", "Low", "Medium", "High", "Charging"};
  for (int i = 0; i < 5; i++) {
    char key[4];
    g_snprintf(key, sizeof key, "%d", i);
    GtkWidget *band = add(colors, box(GTK_ORIENTATION_HORIZONTAL, 12));
    GtkColorDialog *dialog = gtk_color_dialog_new();
    gtk_color_dialog_set_with_alpha(dialog, FALSE);
    gtk_color_dialog_set_title(dialog, names[i]);
    swatches[i] = bind_field(band, gtk_color_dialog_button_new(dialog), key,
                             "notify::rgba", "palette");
    GtkWidget *name = label(band, names[i], "heading");
    gtk_widget_set_hexpand(name, FALSE);
    gtk_widget_set_size_request(name, 96, -1);
    if (i < 4)
      ranges[i] = label(band, "", "dim-label");
    if (i < 3) {
      add(band, gtk_label_new("Up to"));
      limits[i] = spin(band, 99, key, "limit");
      add(band, gtk_label_new("%"));
    }
  }
  button(colors, "Reset battery colors and ranges", "reset_palette");
  GtkWidget *general = page(GTK_STACK(stack), "General");
  startup =
      check(general, "Start at login using the user service", "", "startup");
  hide = check(general, "Hide all disconnected devices", "", "hide");
  notifications =
      check(general, "Notify me when batteries run low", "", "notifications");
  GtkWidget *line = add(general, box(GTK_ORIENTATION_HORIZONTAL, 10));
  label(line, "Low battery threshold", NULL);
  threshold = spin(line, 100, "", "threshold");
  add(line, gtk_label_new("%"));
  button(general, "Reset names, colors and icon styles", "reset");
  message = label(root, "", "error");
  gtk_widget_set_visible(message, FALSE);
  add(root, gtk_separator_new(GTK_ORIENTATION_HORIZONTAL));
  GtkWidget *footer = add(root, box(GTK_ORIENTATION_HORIZONTAL, 10));
  margin(footer, 12);
  button(footer, "Quit", "quit");
  gtk_widget_set_hexpand(
      add(footer, gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 0)), TRUE);
  button(footer, "Refresh", "refresh");
  GtkWidget *done = add(footer, gtk_button_new_with_label("Done"));
  gtk_widget_add_css_class(done, "suggested-action");
  g_signal_connect_swapped(done, "clicked", G_CALLBACK(gtk_window_close),
                           window);
  g_timeout_add(100, tick, NULL);
  if (show)
    gtk_window_present(window);
  g_main_loop_run(loop);
  gtk_window_destroy(window);
  g_main_loop_unref(loop);
  g_hash_table_unref(rows);
  return 0;
}
