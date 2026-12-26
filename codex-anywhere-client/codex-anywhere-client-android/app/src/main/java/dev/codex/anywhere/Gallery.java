package dev.codex.anywhere;

import android.app.Dialog;
import android.graphics.*;
import android.text.TextUtils;
import android.view.*;
import android.widget.*;
import org.json.*;
import static dev.codex.anywhere.Link.obj;

/** One full-size decode at a time. Never let an older request replace another page. */
final class Gallery {
    final MainActivity a;
    final Link origin;
    final JSONArray files;
    final java.util.List<MainActivity.Upload> local;
    final Dialog dialog;
    final ImageView image;
    final TextView title,position,detail,retry;
    final LinearLayout top,bottom;
    final View prev,next,save;
    int index;
    volatile int generation;
    float scale=1,dx,dy;
    boolean pinched;
    static void attachment(MainActivity a,int at){
        JSONArray names=new JSONArray();
        for(MainActivity.Upload item:a.attachment)names.put(obj("name",item.name));
        new Gallery(a,names,at,a.attachment);
    }
    Gallery(MainActivity owner,JSONArray files,int index,java.util.List<MainActivity.Upload> local){
        a=owner;this.files=files;origin=a.sync.link;this.local=local;
        dialog=new Dialog(a,android.R.style.Theme_Material_NoActionBar_Fullscreen);
        FrameLayout frame=new FrameLayout(a);frame.setBackgroundColor(0xff101113);
        image=new ImageView(a);image.setScaleType(ImageView.ScaleType.FIT_CENTER);
        frame.addView(image,-1,-1);
        top=a.stack(true);a.pad(top,10,10);top.setBackgroundColor(0xd916171a);
        top.addView(a.icon("关闭",44,a.white,0x22ffffff,dialog::dismiss));a.gap(top,10);
        title=a.text("",15,a.white,true);title.setSingleLine();title.setEllipsize(TextUtils.TruncateAt.MIDDLE);a.flex(top,title);
        a.gap(top,6);
        save=local!=null?null:a.icon("保存图片",44,a.white,0x22ffffff,()->{
            if(origin==a.sync.link)a.chat.saveAs(files.optJSONObject(this.index));
        });
        if(save!=null)top.addView(save);
        frame.addView(top,new FrameLayout.LayoutParams(-1,-2,Gravity.TOP));
        bottom=a.stack(true);a.pad(bottom,16,12);bottom.setBackgroundColor(0xd916171a);
        prev=a.icon("上一张",44,a.white,0x22ffffff,()->page(this.index-1));
        next=a.icon("下一张",44,a.white,0x22ffffff,()->page(this.index+1));
        bottom.addView(prev);
        LinearLayout meta=a.stack(false);meta.setGravity(Gravity.CENTER);
        position=a.text("",15,a.white,true);detail=a.text("",13,0xffc6c9cd,false);
        position.setGravity(Gravity.CENTER);detail.setGravity(Gravity.CENTER);meta.addView(position,-1,-2);a.gap(meta,3);meta.addView(detail,-1,-2);a.flex(bottom,meta);bottom.addView(next);
        frame.addView(bottom,new FrameLayout.LayoutParams(-1,-2,Gravity.BOTTOM));
        retry=a.pill("重新加载大图",a.white,0xee404246,()->page(this.index));
        FrameLayout.LayoutParams rp=new FrameLayout.LayoutParams(-2,-2,Gravity.BOTTOM|Gravity.CENTER_HORIZONTAL);
        rp.bottomMargin=a.dp(92);frame.addView(retry,rp);
        if(android.os.Build.VERSION.SDK_INT>=30)frame.setOnApplyWindowInsetsListener((v,in)->{
            android.graphics.Insets b=in.getInsets(WindowInsets.Type.systemBars()|WindowInsets.Type.displayCutout());
            v.setPadding(b.left,b.top,b.right,b.bottom);return in;
        });
        ScaleGestureDetector zoom=new ScaleGestureDetector(a,new ScaleGestureDetector.SimpleOnScaleGestureListener(){
            public boolean onScale(ScaleGestureDetector s){
                pinched=true;zoomTo(scale*s.getScaleFactor(),s.getFocusX(),s.getFocusY());return true;
            }
        });
        GestureDetector gestures=new GestureDetector(a,new GestureDetector.SimpleOnGestureListener(){
            public boolean onDown(MotionEvent e){pinched=false;return true;}
            public boolean onScroll(MotionEvent start,MotionEvent e,float x,float y){
                if(scale>1&&e.getPointerCount()==1){dx-=x;dy-=y;apply();}return true;
            }
            public boolean onFling(MotionEvent start,MotionEvent end,float vx,float vy){
                if(!pinched&&scale==1&&start!=null&&Math.abs(vx)>Math.abs(vy)*1.4f&&Math.abs(start.getX()-end.getX())>a.dp(42))
                    page(Gallery.this.index+(vx<0?1:-1));
                return true;
            }
            public boolean onSingleTapConfirmed(MotionEvent e){
                int state=top.getVisibility()==View.VISIBLE?View.INVISIBLE:View.VISIBLE;
                top.setVisibility(state);bottom.setVisibility(state);return true;
            }
            public boolean onDoubleTap(MotionEvent e){zoomTo(scale>1?1:2.5f,e.getX(),e.getY());return true;}
        });
        frame.setOnTouchListener((v,e)->{zoom.onTouchEvent(e);gestures.onTouchEvent(e);return true;});
        image.addOnLayoutChangeListener((v,l,t,r,b,ol,ot,or,ob)->apply());
        dialog.setOnDismissListener(d->{generation++;image.setImageDrawable(null);if(a.gallery==this)a.gallery=null;});
        if(a.gallery!=null)a.gallery.dialog.dismiss();
        a.gallery=this;dialog.setContentView(frame);dialog.show();page(index);
    }
    void zoomTo(float target,float x,float y){
        float z=Math.max(1,Math.min(8,target)),factor=z/scale;
        dx=dx*factor+(x-image.getLeft()-image.getWidth()/2f)*(1-factor);
        dy=dy*factor+(y-image.getTop()-image.getHeight()/2f)*(1-factor);
        scale=z;apply();
    }
    void apply(){
        int w=image.getWidth(),h=image.getHeight();
        if(w<=0||h<=0||image.getDrawable()==null)return;
        int iw=image.getDrawable().getIntrinsicWidth(),ih=image.getDrawable().getIntrinsicHeight();
        if(iw<=0||ih<=0)return;
        float fit=Math.min(w/(float)iw,h/(float)ih)*scale;
        float mx=Math.max(0,(iw*fit-w)/2),my=Math.max(0,(ih*fit-h)/2);
        dx=Math.max(-mx,Math.min(mx,dx));dy=Math.max(-my,Math.min(my,dy));
        image.setScaleX(scale);image.setScaleY(scale);image.setTranslationX(dx);image.setTranslationY(dy);
    }
    void page(int at){
        JSONObject f=files.optJSONObject(at);if(f==null||origin!=a.sync.link)return;
        index=at;int job=++generation;
        if(save!=null)save.setContentDescription(f.optBoolean("original")?"保存原图":"保存图片");
        prev.setVisibility(at>0?View.VISIBLE:View.INVISIBLE);
        next.setVisibility(at+1<files.length()?View.VISIBLE:View.INVISIBLE);
        title.setText(f.optString("name","图片"));position.setText((at+1)+" / "+files.length());
        image.setContentDescription(title.getText());retry.setVisibility(View.GONE);
        detail.setText("正在加载大图…");scale=1;dx=dy=0;
        image.setImageBitmap(local==null?a.images.get(f.optString("id")):local.get(at).preview);apply();
        a.sync.io.execute(()->{
            if(generation!=job||origin!=a.sync.link)return;
            Bitmap decoded=null;BitmapFactory.Options meta=new BitmapFactory.Options();
            try{
                byte[] bytes=local==null?origin.media(f.getString("id")):android.util.Base64.decode(local.get(at).data,android.util.Base64.DEFAULT);
                if(generation!=job)return;
                meta.inJustDecodeBounds=true;BitmapFactory.decodeByteArray(bytes,0,bytes.length,meta);
                decoded=Chat.decode(bytes,4096);
            }catch(Exception ignored){}
            final Bitmap result=decoded;
            a.runOnUiThread(()->{
                if(job!=generation||origin!=a.sync.link||!dialog.isShowing()||a.isDestroyed())return;
                if(result==null){
                    detail.setText(image.getDrawable()==null?"图片加载失败":"大图不可用，当前显示预览");
                    retry.setVisibility(View.VISIBLE);return;
                }
                image.setImageBitmap(result);apply();
                String size=meta.outWidth+" × "+meta.outHeight;
                detail.setText(size+(local!=null?"  ·  待发送":f.optBoolean("original")?"  ·  原图":
                    Math.max(meta.outWidth,meta.outHeight)<=240?"  ·  小尺寸图片":""));
            });
        });
    }
}
