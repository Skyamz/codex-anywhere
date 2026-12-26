package dev.codex.anywhere;

import android.app.Activity;
import android.os.Bundle;
import android.content.*;
import android.graphics.*;
import android.hardware.Camera;
import android.view.*;
import android.widget.*;
import com.google.zxing.*;
import com.google.zxing.qrcode.QRCodeReader;
import java.util.concurrent.*;
import java.util.concurrent.atomic.AtomicBoolean;

@SuppressWarnings("deprecation")
public final class Scanner extends Activity implements SurfaceHolder.Callback {
    private Camera camera;
    private final ExecutorService decoder=Executors.newSingleThreadExecutor();
    private final AtomicBoolean scanning=new AtomicBoolean();
    SurfaceHolder holder;
    public void onCreate(Bundle b){
        super.onCreate(b);
        FrameLayout root=new FrameLayout(this);
        SurfaceView preview=new SurfaceView(this);
        holder=preview.getHolder();holder.addCallback(this);root.addView(preview);
        root.addView(new View(this){
            protected void onDraw(Canvas canvas){
                int w=getWidth(),h=getHeight();float d=getResources().getDisplayMetrics().density;
                float r=Math.min(w,h)*.36f;
                RectF frame=new RectF(w/2f-r,h/2f-r,w/2f+r,h/2f+r);
                Paint p=new Paint(Paint.ANTI_ALIAS_FLAG);p.setColor(0x99000000);
                Path mask=new Path();mask.addRect(0,0,w,h,Path.Direction.CW);
                mask.addRoundRect(frame,20*d,20*d,Path.Direction.CCW);canvas.drawPath(mask,p);
                p.setColor(0xff24f1c1);p.setStyle(Paint.Style.STROKE);p.setStrokeWidth(2*d);
                canvas.drawRoundRect(frame,20*d,20*d,p);
                p.setStyle(Paint.Style.FILL);p.setColor(Color.WHITE);p.setTextAlign(Paint.Align.CENTER);
                p.setTextSize(17*d);canvas.drawText("扫描主机的局域网配对码",w/2f,frame.top-42*d,p);
                p.setTextSize(14*d);canvas.drawText("仅识别 Codex Anywhere 配对链接",w/2f,frame.bottom+44*d,p);
            }
        });
        TextView close=new TextView(this);close.setText("×  返回");close.setTextSize(17);close.setTextColor(Color.WHITE);
        close.setPadding(48,100,60,40);close.setOnClickListener(v->finish());
        root.addView(close,new FrameLayout.LayoutParams(-2,-2));setContentView(root);
    }
    public void surfaceCreated(SurfaceHolder h){open();}
    public void surfaceChanged(SurfaceHolder h,int f,int w,int ht){}
    public void surfaceDestroyed(SurfaceHolder h){release();}
    protected void onResume(){super.onResume();if(holder.getSurface().isValid())open();}
    protected void onPause(){release();super.onPause();}
    protected void onDestroy(){decoder.shutdownNow();super.onDestroy();}
    void release(){if(camera!=null){camera.setPreviewCallback(null);camera.stopPreview();camera.release();camera=null;}}
    void open(){
        if(camera!=null)return;
        try{
            camera=Camera.open();
            Camera.Parameters params=camera.getParameters();
            if(params.getSupportedFocusModes().contains(Camera.Parameters.FOCUS_MODE_CONTINUOUS_PICTURE))
                params.setFocusMode(Camera.Parameters.FOCUS_MODE_CONTINUOUS_PICTURE);
            camera.setParameters(params);camera.setDisplayOrientation(90);camera.setPreviewDisplay(holder);
            Camera.Size size=camera.getParameters().getPreviewSize();
            camera.setPreviewCallback((data,cam)->{
                if(data==null||!scanning.compareAndSet(false,true))return;
                decoder.execute(()->{
                    try{
                        PlanarYUVLuminanceSource src=new PlanarYUVLuminanceSource(data,size.width,size.height,0,0,size.width,size.height,false);
                        String text=new QRCodeReader().decode(new BinaryBitmap(new com.google.zxing.common.HybridBinarizer(src))).getText();
                        new Link(text);
                        runOnUiThread(()->{setResult(RESULT_OK,new Intent().putExtra("url",text));finish();});
                    }catch(Exception ignored){scanning.set(false);}
                });
            });camera.startPreview();
        }catch(Exception e){Toast.makeText(this,"相机不可用，请粘贴配对链接",Toast.LENGTH_LONG).show();finish();}
    }
}
