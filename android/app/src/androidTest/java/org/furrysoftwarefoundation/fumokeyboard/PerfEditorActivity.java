package org.furrysoftwarefoundation.fumokeyboard;

import android.app.Activity;
import android.content.Intent;
import android.content.Context;
import android.content.BroadcastReceiver;
import android.content.IntentFilter;
import android.os.Bundle;
import android.text.Editable;
import android.text.InputType;
import android.text.TextWatcher;
import android.view.View;
import android.view.inputmethod.InputMethodManager;
import android.widget.EditText;

/** Native editor in the test APK's own process, like a normal external app. */
public class PerfEditorActivity extends Activity {
    private EditText editor;
    private int capsQueries;
    private String channel;
    private String receiverPackage;
    private int editorActions;
    private int lastEditorAction;
    private int connections;
    private int imeBottom;
    private boolean startupBenchmark;
    private long startupRequestId;
    private long startupRequestNs;
    private String startupCohort;
    private boolean startupShowing;
    private boolean startupSettled;
    private boolean startupAnimationObserved;
    private boolean startupAlive = true;
    private boolean startupEditorReady;
    private boolean startupInputTargetReady;
    private boolean startupShowDispatched;
    private final String startupInstance = java.util.UUID.randomUUID().toString();
    private final java.util.Set<android.view.WindowInsetsAnimation> startupAnimations = new java.util.HashSet<>();
    private void startupEvent(String event) {
        startupEvent(event,System.nanoTime());
    }
    private void startupEvent(String event,long timestampNs) {
        if (!startupBenchmark) return;
        sendBroadcast(new Intent("org.furrysoftwarefoundation.fumokeyboard.PERF_STARTUP")
            .setPackage(receiverPackage).putExtra("channel",channel).putExtra("requestId",startupRequestId)
            .putExtra("cohort",startupCohort).putExtra("event",event).putExtra("timestampNs",timestampNs)
            .putExtra("requestNs",startupRequestNs).putExtra("showing",startupShowing)
            .putExtra("imeBottom",imeBottom).putExtra("editorPid",android.os.Process.myPid())
            .putExtra("activityInstance",startupInstance).putExtra("connections",connections)
            .putExtra("editorFocused",editor.hasFocus()).putExtra("windowFocused",editor.hasWindowFocus())
            .putExtra("attached",editor.isAttachedToWindow()).putExtra("inputTargetReady",startupInputTargetReady)
            .putExtra("windowFlags",getWindow().getAttributes().flags)
            .putExtra("softInputMode",getWindow().getAttributes().softInputMode)
            .putExtra("animationObserved",startupAnimationObserved));
    }
    private boolean startupLive() {return startupAlive&&!isFinishing()&&!isDestroyed();}
    private void awaitStartupEditorReady(long deadline) {
        editor.postOnAnimation(() -> {
            if(!startupLive()||startupEditorReady)return;
            if(editor.isAttachedToWindow()&&editor.isLaidOut()&&editor.hasWindowFocus()) {
                startupEditorReady=true;startupEvent("editor_ready");
            }else if(android.os.SystemClock.uptimeMillis()<deadline)awaitStartupEditorReady(deadline);
            else startupEvent("editor_ready_timeout");
        });
    }
    private void awaitStartupInputTarget(long request,long deadline) {
        editor.postOnAnimation(() -> {
            if(!startupLive()||request!=startupRequestId||!startupShowing||startupShowDispatched)return;
            if(editor.isAttachedToWindow()&&editor.isLaidOut()&&editor.hasWindowFocus()&&editor.hasFocus()
                &&connections>0&&getSystemService(InputMethodManager.class).isActive(editor)) {
                startupInputTargetReady=true;startupEvent("input_target_ready");
                // This is a single dispatch after the real served-view fence,
                // never a show retry. The request clock includes this wait.
                long dispatched=System.nanoTime();
                startupShowDispatched=true;
                getWindow().getInsetsController().show(android.view.WindowInsets.Type.ime());
                startupEvent("show_dispatched",dispatched);
                if(startupTargetVisible())startupFrameFence();
            }else if(android.os.SystemClock.uptimeMillis()<deadline)awaitStartupInputTarget(request,deadline);
            else startupEvent("input_target_timeout");
        });
    }
    private boolean startupTargetVisible() {return (imeBottom > 0) == startupShowing;}
    private void settleStartup(String event) {
        if (startupRequestId==0 || startupSettled || !startupTargetVisible()
            ||(startupShowing&&!startupShowDispatched)) return;
        startupSettled=true;
        android.os.Trace.endAsyncSection(startupShowing?"FumoStartupShow":"FumoStartupHide",(int)startupRequestId);
        startupEvent(event);
    }
    private void startupFrameFence() {
        if(startupRequestId==0)return;
        final long request=startupRequestId;
        editor.postOnAnimation(() -> editor.postOnAnimation(() -> {
            if(startupLive()&&request==startupRequestId && startupAnimations.isEmpty() && startupTargetVisible())
                settleStartup(startupAnimationObserved?"settled_after_animation":"settled_no_animation");
        }));
    }
    private void requestStartup(boolean show,Intent intent) {
        if(!startupBenchmark)return;
        if(startupRequestId!=0&&!startupSettled)
            android.os.Trace.endAsyncSection(startupShowing?"FumoStartupShow":"FumoStartupHide",(int)startupRequestId);
        startupRequestId=intent.getLongExtra("requestId",0);startupCohort=intent.getStringExtra("cohort");
        startupShowing=show;startupSettled=false;startupAnimationObserved=false;startupInputTargetReady=false;startupShowDispatched=false;
        startupRequestNs=System.nanoTime();
        android.os.Trace.beginAsyncSection(show?"FumoStartupShow":"FumoStartupHide",(int)startupRequestId);
        startupEvent("request");
        if(show) {
            getWindow().setSoftInputMode((getWindow().getAttributes().softInputMode
                &~android.view.WindowManager.LayoutParams.SOFT_INPUT_MASK_STATE)
                |android.view.WindowManager.LayoutParams.SOFT_INPUT_STATE_UNSPECIFIED);
            getWindow().clearFlags(android.view.WindowManager.LayoutParams.FLAG_ALT_FOCUSABLE_IM);
            editor.setFocusableInTouchMode(true);editor.requestFocus();
            awaitStartupInputTarget(startupRequestId,android.os.SystemClock.uptimeMillis()+10_000);
        }else getSystemService(InputMethodManager.class).hideSoftInputFromWindow(editor.getWindowToken(),0);
        if(!show&&startupTargetVisible())startupFrameFence();
    }
    private final BroadcastReceiver controls=new BroadcastReceiver(){
        @Override public void onReceive(Context context,Intent intent){
            if(!java.util.Objects.equals(channel,intent.getStringExtra("channel")))return;
            String command=intent.getStringExtra("command");
            if("startup-show".equals(command)||"startup-hide".equals(command)){
                requestStartup("startup-show".equals(command),intent);
            }else if("startup-finish".equals(command)&&startupBenchmark){startupAlive=false;finish();
            }else if("replace".equals(command)){
                android.view.inputmethod.BaseInputConnection.removeComposingSpans(editor.getText());
                editor.setText(intent.getStringExtra("text"));editor.setSelection(editor.length());
                getSystemService(InputMethodManager.class).restartInput(editor);
            }else if("selection".equals(command)){
                int start=Math.max(0,Math.min(editor.length(),intent.getIntExtra("start",editor.length())));
                int end=Math.max(0,Math.min(editor.length(),intent.getIntExtra("end",start)));
                editor.setSelection(start,end);
            }else if("show".equals(command)){
                editor.requestFocus();getSystemService(InputMethodManager.class).showSoftInput(editor,InputMethodManager.SHOW_IMPLICIT);
            }else if("mode".equals(command)){
                int type=intent.getIntExtra("inputType",InputType.TYPE_CLASS_TEXT);
                // Keep an editable key listener while advertising a legacy
                // hardware-key-only connection to the IME.
                editor.setInputType(type==InputType.TYPE_NULL?InputType.TYPE_CLASS_TEXT:type);
                editor.setRawInputType(type);
                editor.setImeOptions(intent.getIntExtra("imeOptions",0));
                editor.requestFocus();getSystemService(InputMethodManager.class).restartInput(editor);
                getSystemService(InputMethodManager.class).showSoftInput(editor,InputMethodManager.SHOW_IMPLICIT);
            }else if("completions".equals(command)){
                getSystemService(InputMethodManager.class).displayCompletions(editor,
                    new android.view.inputmethod.CompletionInfo[]{new android.view.inputmethod.CompletionInfo(91,0,"host-choice")});
            }
            reportState(intent.getLongExtra("requestId",0));
        }
    };
    private void reportState(long requestId){
        sendBroadcast(new Intent("org.furrysoftwarefoundation.fumokeyboard.PERF_STATE")
            .setPackage(receiverPackage).putExtra("channel",channel).putExtra("requestId",requestId)
            .putExtra("text",editor.getText().toString()).putExtra("selectionStart",editor.getSelectionStart())
            .putExtra("selectionEnd",editor.getSelectionEnd()).putExtra("inputType",editor.getInputType())
            .putExtra("imeBottom",imeBottom).putExtra("actions",editorActions).putExtra("lastAction",lastEditorAction).putExtra("connections",connections));
    }
    @Override public void onCreate(Bundle saved) {
        super.onCreate(saved);
        startupBenchmark=getIntent().getBooleanExtra("startupBenchmark",false);
        getWindow().setSoftInputMode((startupBenchmark?android.view.WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_HIDDEN:android.view.WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_VISIBLE) | android.view.WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE);
        if(startupBenchmark)getWindow().addFlags(android.view.WindowManager.LayoutParams.FLAG_ALT_FOCUSABLE_IM);
        channel=getIntent().getStringExtra("channel");
        receiverPackage=getIntent().getStringExtra("receiverPackage");
        if(receiverPackage==null)receiverPackage="org.furrysoftwarefoundation.fumokeyboard";
        editor = new EditText(this) {
            @Override public android.view.inputmethod.InputConnection onCreateInputConnection(android.view.inputmethod.EditorInfo info) {
                if (editor.getInputType()==InputType.TYPE_NULL) {
                    info.inputType=InputType.TYPE_NULL;connections++;
                    return new android.view.inputmethod.BaseInputConnection(editor,false) {
                        @Override public boolean sendKeyEvent(android.view.KeyEvent event) {
                            editor.post(() -> editor.dispatchKeyEvent(event));return true;
                        }
                        @Override public boolean commitText(CharSequence text,int position) {return false;}
                        @Override public boolean setComposingText(CharSequence text,int position) {return false;}
                    };
                }
                android.view.inputmethod.InputConnection original = super.onCreateInputConnection(info);
                if (original == null) return null;
                connections++;
                startupEvent("input_connection");
                return new android.view.inputmethod.InputConnectionWrapper(original, false) {
                    @Override public int getCursorCapsMode(int modes) {
                        capsQueries++;
                        return super.getCursorCapsMode(modes);
                    }
                    @Override public boolean commitCompletion(android.view.inputmethod.CompletionInfo completion) {
                        editor.post(() -> {editor.setText(completion.getText());editor.setSelection(editor.length());});
                        return true;
                    }
                };
            }
        };
        editor.setGravity(android.view.Gravity.TOP | android.view.Gravity.START);
        editor.setInputType(getIntent().getIntExtra("inputType",InputType.TYPE_CLASS_TEXT | getIntent().getIntExtra("capFlags", 0)));
        editor.setImeOptions(getIntent().getIntExtra("imeOptions",0));
        editor.setContentDescription("Fumo native test editor");
        editor.setOnEditorActionListener((view,action,event)->{editorActions++;lastEditorAction=action;reportState(0);return action!=android.view.inputmethod.EditorInfo.IME_NULL;});
        String encoded = getIntent().getStringExtra("initialBase64");
        if (encoded != null) {
            String initial = new String(android.util.Base64.decode(encoded, android.util.Base64.DEFAULT), java.nio.charset.StandardCharsets.UTF_8);
            editor.setText(initial);
            editor.setSelection(initial.length());
        }
        editor.setImportantForAutofill(View.IMPORTANT_FOR_AUTOFILL_NO);
        editor.addTextChangedListener(new TextWatcher() {
            @Override public void beforeTextChanged(CharSequence s, int start, int count, int after) {}
            @Override public void afterTextChanged(Editable s) {}
            @Override public void onTextChanged(CharSequence s, int start, int before, int count) {
                long changed = System.nanoTime();
                sendBroadcast(new Intent("org.furrysoftwarefoundation.fumokeyboard.PERF_TEXT")
                    .setPackage(receiverPackage)
                    .putExtra("channel", channel).putExtra("text", s.toString())
                    .putExtra("changed", changed).putExtra("editorPid", android.os.Process.myPid()).putExtra("capsQueries", capsQueries));
            }
        });
        editor.setOnApplyWindowInsetsListener((view, insets) -> {
            imeBottom=insets.getInsets(android.view.WindowInsets.Type.ime()).bottom;
            android.util.Log.i("FumoEditorInsets", "imeBottom=" + imeBottom);
            if(startupBenchmark&&!startupSettled){startupEvent("insets");if(startupTargetVisible())startupFrameFence();}
            return insets;
        });
        if(startupBenchmark)editor.setWindowInsetsAnimationCallback(new android.view.WindowInsetsAnimation.Callback(android.view.WindowInsetsAnimation.Callback.DISPATCH_MODE_CONTINUE_ON_SUBTREE) {
            @Override public void onPrepare(android.view.WindowInsetsAnimation animation) {
                if((animation.getTypeMask()&android.view.WindowInsets.Type.ime())!=0){
                    startupAnimations.add(animation);startupAnimationObserved=true;startupEvent("animation_prepare");
                }
            }
            @Override public android.view.WindowInsetsAnimation.Bounds onStart(android.view.WindowInsetsAnimation animation,android.view.WindowInsetsAnimation.Bounds bounds) {
                if(startupAnimations.contains(animation))startupEvent("animation_start");return bounds;
            }
            @Override public android.view.WindowInsets onProgress(android.view.WindowInsets insets,java.util.List<android.view.WindowInsetsAnimation> animations) {
                imeBottom=insets.getInsets(android.view.WindowInsets.Type.ime()).bottom;
                return insets;
            }
            @Override public void onEnd(android.view.WindowInsetsAnimation animation) {
                if(startupAnimations.remove(animation)){
                    startupEvent("animation_end");
                    if(startupAnimations.isEmpty())settleStartup("settled_after_animation");
                }
            }
        });
        setContentView(editor);
        registerReceiver(controls,new IntentFilter("org.furrysoftwarefoundation.fumokeyboard.PERF_CONTROL"),Context.RECEIVER_EXPORTED);
        if(startupBenchmark){
            editor.setFocusableInTouchMode(false);editor.clearFocus();
            awaitStartupEditorReady(android.os.SystemClock.uptimeMillis()+10_000);
        }else editor.requestFocus();
    }
    @Override public void onDestroy(){startupAlive=false;unregisterReceiver(controls);super.onDestroy();}
    @Override public void onWindowFocusChanged(boolean focused) {
        super.onWindowFocusChanged(focused);
        if (focused && editor != null && !startupBenchmark) editor.postDelayed(() -> getSystemService(InputMethodManager.class).showSoftInput(editor, InputMethodManager.SHOW_IMPLICIT), 100);
    }
}
