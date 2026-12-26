package dev.codex.anywhere;

import android.app.Dialog;
import android.graphics.*;
import android.view.*;
import android.widget.*;
import java.io.ByteArrayOutputStream;
import java.util.ArrayList;

final class Sketch extends View {
    private static final class Stroke {
        final Path path=new Path();
        final Paint ink=new Paint(Paint.ANTI_ALIAS_FLAG);
        Stroke(float x,float y,int color,float width){
            ink.setColor(color);ink.setStrokeWidth(width);ink.setStrokeJoin(Paint.Join.ROUND);
            ink.setStrokeCap(Paint.Cap.ROUND);ink.setStyle(Paint.Style.STROKE);
            path.moveTo(x,y);path.lineTo(x+.01f,y);
        }
    }
    final ArrayList<Stroke> strokes=new ArrayList<>();
    final MainActivity a;
    int color;
    Stroke current;
    Sketch(MainActivity a){
        super(a);this.a=a;color=a.ink;
        setBackgroundColor(Color.WHITE);setContentDescription("绘图画布");
    }
    protected void onDraw(Canvas canvas){
        for(Stroke s:strokes)canvas.drawPath(s.path,s.ink);
    }
    public boolean onTouchEvent(MotionEvent e){
        switch(e.getActionMasked()){
            case MotionEvent.ACTION_DOWN:
                current=new Stroke(e.getX(),e.getY(),color,a.dp(3));
                strokes.add(current);break;
            case MotionEvent.ACTION_MOVE:
            case MotionEvent.ACTION_UP:
                if(current!=null){
                    for(int i=0;i<e.getHistorySize();i++)current.path.lineTo(e.getHistoricalX(i),e.getHistoricalY(i));
                    current.path.lineTo(e.getX(),e.getY());
                    if(e.getActionMasked()==MotionEvent.ACTION_UP)current=null;
                }
                break;
            case MotionEvent.ACTION_CANCEL:
                strokes.remove(current);current=null;break;
        }
        invalidate();return true;
    }
    static void open(MainActivity a){
        Link original=a.sync.link;
        Dialog dialog=new Dialog(a,android.R.style.Theme_Material_Light_Dialog_NoActionBar);
        LinearLayout box=a.stack(false);box.setBackground(a.bg(a.white,20,0));a.pad(box,10,10);
        Sketch pad=new Sketch(a);
        LinearLayout header=a.stack(true);
        header.addView(a.pill("取消",a.gray,a.white,dialog::dismiss));
        TextView title=a.text("绘图",17,a.ink,true);title.setGravity(Gravity.CENTER);a.flex(header,title);
        header.addView(a.pill("添加",a.white,a.ink,()->{
            if(pad.strokes.isEmpty()){a.info("请先绘制草图");return;}
            if(original!=a.sync.link){dialog.dismiss();return;}
            float scale=Math.min(1f,1440f/Math.max(pad.getWidth(),pad.getHeight()));
            Bitmap image=Bitmap.createBitmap(Math.max(1,Math.round(pad.getWidth()*scale)),Math.max(1,Math.round(pad.getHeight()*scale)),Bitmap.Config.ARGB_8888);
            Canvas canvas=new Canvas(image);canvas.scale(scale,scale);pad.draw(canvas);
            dialog.dismiss();
            a.readingAttachment=true;a.updateComposer();
            a.sync.io.execute(()->{
                ByteArrayOutputStream bytes=new ByteArrayOutputStream();
                boolean ok=image.compress(Bitmap.CompressFormat.PNG,100,bytes);image.recycle();
                Bitmap preview=ok?Chat.decode(bytes.toByteArray(),1024):null;
                String png=ok&&bytes.size()<=8388608?android.util.Base64.encodeToString(bytes.toByteArray(),android.util.Base64.NO_WRAP):null;
                a.runOnUiThread(()->{
                    if(original!=a.sync.link||a.isDestroyed())return;
                    a.readingAttachment=false;a.updateComposer();
                    if(png==null){a.info("无法导出草图");return;}
                    a.appendUploads(java.util.Collections.singletonList(new MainActivity.Upload("草图.png",png,preview,bytes.size())));
                });
            });
        }));
        box.addView(header);a.gap(box,8);a.rule(box);a.flex(box,pad);a.rule(box);a.gap(box,8);
        LinearLayout bar=a.stack(true);
        int[] colors={a.ink,0xff226de0,0xffde4343,a.green};
        String[] names={"黑色","蓝色","红色","绿色"};
        for(int i=0;i<colors.length;i++){
            final int color=colors[i];TextView dot=a.text(i==0?"◉":"●",23,color,false);
            dot.setContentDescription(names[i]);dot.setGravity(Gravity.CENTER);dot.setMinHeight(a.dp(44));
            dot.setOnClickListener(v->{
                pad.color=color;
                for(int k=0;k<colors.length;k++)((TextView)bar.getChildAt(k)).setText(colors[k]==color?"◉":"●");
            });
            a.flex(bar,dot);
        }
        bar.addView(a.pill("撤销",a.ink,a.pale,()->{
            if(!pad.strokes.isEmpty()){pad.strokes.remove(pad.strokes.size()-1);pad.invalidate();}
        }));
        box.addView(bar);dialog.setContentView(box);
        Window w=dialog.getWindow();w.setBackgroundDrawable(new android.graphics.drawable.ColorDrawable(Color.TRANSPARENT));
        dialog.show();w.setLayout(Math.min(a.dp(640),a.getResources().getDisplayMetrics().widthPixels-a.dp(20)),(int)(a.getResources().getDisplayMetrics().heightPixels*.8f));
    }
}

