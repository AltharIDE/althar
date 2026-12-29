package dev.althar.trial;

import android.app.Activity;
import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Paint;
import android.os.Bundle;
import android.view.View;
import android.widget.Button;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.TextView;

/** What the trial drives, as the iOS one's: a list to add to, a screen that changes colour whole at a press, and one that never stops moving. */
public class Main extends Activity {
  @Override
  protected void onCreate(Bundle saved) {
    super.onCreate(saved);
    String screen = getIntent().getStringExtra("screen");
    if ("flash".equals(screen)) setContentView(flash());
    else if ("motion".equals(screen)) setContentView(new Motion(this));
    else setContentView(list());
  }

  private View list() {
    LinearLayout all = new LinearLayout(this);
    all.setOrientation(LinearLayout.VERTICAL);
    all.setPadding(40, 160, 40, 40);
    TextView title = new TextView(this);
    title.setText("1 to buy");
    EditText draft = new EditText(this);
    draft.setHint("New item");
    Button add = new Button(this);
    add.setText("Add item");
    add.setAllCaps(false);
    LinearLayout items = new LinearLayout(this);
    items.setOrientation(LinearLayout.VERTICAL);
    add.setOnClickListener(
        pressed -> {
          TextView item = new TextView(this);
          item.setText(draft.getText().toString());
          items.addView(item);
          draft.setText("");
          title.setText((items.getChildCount() + 1) + " to buy");
        });
    all.addView(title);
    all.addView(draft);
    all.addView(add);
    all.addView(items);
    return all;
  }

  private View flash() {
    View whole = new View(this);
    whole.setBackgroundColor(Color.BLUE);
    boolean[] on = {false};
    whole.setOnClickListener(
        pressed -> {
          on[0] = !on[0];
          whole.setBackgroundColor(on[0] ? Color.RED : Color.BLUE);
        });
    return whole;
  }

  private static class Motion extends View {
    private final Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);

    Motion(Context context) {
      super(context);
    }

    @Override
    protected void onDraw(Canvas canvas) {
      canvas.drawColor(Color.WHITE);
      double now = System.nanoTime() / 1e9;
      for (int i = 0; i < 60; i++) {
        paint.setColor(Color.HSVToColor(new float[] {i * 6f, 0.8f, 0.9f}));
        canvas.drawCircle(
            (float) ((Math.sin(now * 1.3 + i) + 1) / 2 * getWidth()),
            (float) ((Math.cos(now * 0.9 + i * 1.7) + 1) / 2 * getHeight()),
            66,
            paint);
      }
      postInvalidateOnAnimation();
    }
  }
}
